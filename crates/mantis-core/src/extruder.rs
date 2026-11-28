//! Extruder calibration based on volumetric flow.
//!
//!   flow (mm³/s) = print speed (mm/s) × bead width (mm) × bead height (mm)
//!   extruder speed = slope × flow + intercept
//!
//! The line is fitted to the calibration sheet. Values the operator confirms
//! on real prints are added as "field" points with extra weight, so the line
//! moves toward what actually works on the machine.

use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PointSource {
    /// Measured calibration row for this material.
    Sheet,
    /// Row copied from the base material when this material was created.
    Inherited,
    /// Value the operator confirmed on a real print.
    Field,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalPoint {
    pub print_speed_mm_s: f64,
    pub bead_width_mm: f64,
    pub bead_height_mm: f64,
    pub flow_mm3_s: f64,
    pub extruder_speed: f64,
    pub source: PointSource,
    #[serde(default)]
    pub note: String,
    /// Date the value was recorded (YYYY-MM-DD), for print results.
    #[serde(default)]
    pub date: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct LinearFit {
    pub slope: f64,
    pub intercept: f64,
    pub r_squared: f64,
    pub rms_error: f64,
    pub n_points: usize,
}

impl LinearFit {
    pub fn predict(&self, flow_mm3_s: f64) -> f64 {
        self.slope * flow_mm3_s + self.intercept
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Suggestion {
    pub flow_mm3_s: f64,
    pub extruder_speed: f64,
    /// Flow outside the range of measured data.
    pub extrapolated: bool,
    /// ± band (2 × RMS error) for the UI.
    pub uncertainty: f64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub enum ImportNote {
    /// The sheet's flow column does not match speed × width × height.
    FlowColumnMismatch { row: usize, sheet: f64, computed: f64 },
}

#[derive(Debug)]
pub enum CalError {
    NotEnoughPoints,
    AllSameFlow,
    MissingColumn(&'static str),
    Io(std::io::Error),
    Parse(String),
}

impl std::fmt::Display for CalError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CalError::NotEnoughPoints => write!(f, "need at least 2 data points to fit a line"),
            CalError::AllSameFlow => write!(f, "all data points have the same flow"),
            CalError::MissingColumn(c) => write!(f, "could not find a '{c}' column in the sheet"),
            CalError::Io(e) => write!(f, "{e}"),
            CalError::Parse(m) => write!(f, "{m}"),
        }
    }
}
impl std::error::Error for CalError {}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtruderProfile {
    pub name: String,
    /// Label for the extruder value, e.g. "RPM".
    pub extruder_unit: String,
    /// How much a field point counts compared with a sheet row.
    pub field_weight: f64,
    /// Inherited rows stop counting once the material has its own print
    /// results at this many different flows. 0 = never.
    #[serde(default = "default_drop_inherited")]
    pub drop_inherited_after: usize,
    pub points: Vec<CalPoint>,
}

fn default_drop_inherited() -> usize {
    3
}

impl ExtruderProfile {
    pub fn new(name: impl Into<String>, extruder_unit: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            extruder_unit: extruder_unit.into(),
            field_weight: 3.0,
            drop_inherited_after: default_drop_inherited(),
            points: Vec::new(),
        }
    }

    /// Import a sheet given as rows of cells (from CSV or XLSX).
    ///
    /// The header row is found automatically (the first row with an
    /// "extruder" column). Columns are matched by name:
    /// print speed, bead width, bead height, volumetric/flow, extruder.
    /// Title rows and blank rows are skipped. Flow is always recomputed as
    /// speed × width × height; a note is returned where the sheet differs.
    pub fn import_rows(&mut self, rows: &[Vec<String>]) -> Result<Vec<ImportNote>, CalError> {
        let header_idx = rows
            .iter()
            .position(|r| {
                let has = |k: &str| r.iter().any(|c| c.to_lowercase().contains(k));
                has("extruder") && has("width") && has("height")
            })
            .ok_or(CalError::MissingColumn("extruder"))?;
        let header: Vec<String> = rows[header_idx].iter().map(|c| c.to_lowercase()).collect();
        let find = |pred: &dyn Fn(&str) -> bool| header.iter().position(|h| pred(h));
        let c_ext = find(&|h| h.contains("extruder")).ok_or(CalError::MissingColumn("extruder"))?;
        let c_speed = find(&|h| h.contains("speed") && !h.contains("extruder")).ok_or(CalError::MissingColumn("print speed"))?;
        let c_w = find(&|h| h.contains("width")).ok_or(CalError::MissingColumn("bead width"))?;
        let c_h = find(&|h| h.contains("height")).ok_or(CalError::MissingColumn("bead height"))?;
        let c_flow = find(&|h| h.contains("volumetric") || h.contains("flow") || h.contains("output"));

        let mut notes = Vec::new();
        for (ri, row) in rows.iter().enumerate().skip(header_idx + 1) {
            let num = |c: usize| row.get(c).and_then(|s| s.trim().parse::<f64>().ok());
            let (Some(v), Some(w), Some(h), Some(e)) = (num(c_speed), num(c_w), num(c_h), num(c_ext)) else {
                continue; // blank or non-numeric row
            };
            let flow = v * w * h;
            if let Some(sf) = c_flow.and_then(num)
                && (sf - flow).abs() > 0.01 * flow.max(1e-9)
            {
                notes.push(ImportNote::FlowColumnMismatch { row: ri + 1, sheet: sf, computed: flow });
            }
            self.points.push(CalPoint {
                print_speed_mm_s: v,
                bead_width_mm: w,
                bead_height_mm: h,
                flow_mm3_s: flow,
                extruder_speed: e,
                source: PointSource::Sheet,
                note: String::new(),
                date: String::new(),
            });
        }
        if self.points.len() < 2 {
            return Err(CalError::NotEnoughPoints);
        }
        Ok(notes)
    }

    pub fn import_csv(&mut self, text: &str) -> Result<Vec<ImportNote>, CalError> {
        let rows: Vec<Vec<String>> = text
            .lines()
            .map(|l| l.split([',', ';', '\t']).map(|c| c.trim().trim_matches('"').to_string()).collect())
            .collect();
        self.import_rows(&rows)
    }

    /// Import the first worksheet of an .xlsx/.xls/.ods file.
    pub fn import_spreadsheet<P: AsRef<Path>>(&mut self, path: P) -> Result<Vec<ImportNote>, CalError> {
        use calamine::{open_workbook_auto, Data, Reader};
        let mut wb = open_workbook_auto(path).map_err(|e| CalError::Parse(e.to_string()))?;
        let range = wb
            .worksheet_range_at(0)
            .ok_or_else(|| CalError::Parse("workbook has no sheets".into()))?
            .map_err(|e| CalError::Parse(e.to_string()))?;
        let rows: Vec<Vec<String>> = range
            .rows()
            .map(|r| {
                r.iter()
                    .map(|c| match c {
                        Data::Float(f) => f.to_string(),
                        Data::Int(i) => i.to_string(),
                        Data::String(s) => s.clone(),
                        Data::Empty => String::new(),
                        other => other.to_string(),
                    })
                    .collect()
            })
            .collect();
        self.import_rows(&rows)
    }

    /// Record an extruder value that worked on a real print.
    pub fn add_field_result(&mut self, print_speed_mm_s: f64, bead_width_mm: f64, bead_height_mm: f64, extruder_speed: f64, note: impl Into<String>) {
        self.points.push(CalPoint {
            print_speed_mm_s,
            bead_width_mm,
            bead_height_mm,
            flow_mm3_s: print_speed_mm_s * bead_width_mm * bead_height_mm,
            extruder_speed,
            source: PointSource::Field,
            note: note.into(),
            date: today(),
        });
    }

    /// Number of different flows (to 1 mm³/s) with the operator's own results.
    pub fn own_result_flows(&self) -> usize {
        let mut f: Vec<i64> = self
            .points
            .iter()
            .filter(|p| p.source == PointSource::Field)
            .map(|p| p.flow_mm3_s.round() as i64)
            .collect();
        f.sort_unstable();
        f.dedup();
        f.len()
    }

    /// True when inherited rows are still part of the fit.
    pub fn uses_inherited(&self) -> bool {
        self.points.iter().any(|p| p.source == PointSource::Inherited)
            && (self.drop_inherited_after == 0 || self.own_result_flows() < self.drop_inherited_after)
    }

    /// Weight of one point in the fit (0 = not used).
    pub fn weight(&self, p: &CalPoint) -> f64 {
        match p.source {
            PointSource::Sheet => 1.0,
            PointSource::Inherited => {
                if self.uses_inherited() {
                    1.0
                } else {
                    0.0
                }
            }
            PointSource::Field => self.field_weight,
        }
    }

    pub fn count(&self, source: PointSource) -> usize {
        self.points.iter().filter(|p| p.source == source).count()
    }

    pub fn fit(&self) -> Result<LinearFit, CalError> {
        let pts: Vec<(f64, f64, f64)> = self
            .points
            .iter()
            .map(|p| (p.flow_mm3_s, p.extruder_speed, self.weight(p)))
            .filter(|p| p.2 > 0.0)
            .collect();
        weighted_linear_fit(&pts)
    }

    /// Fit from the base data only (sheet and inherited rows, no print
    /// results), to show "before vs after" in the UI.
    pub fn fit_sheet_only(&self) -> Result<LinearFit, CalError> {
        let pts: Vec<(f64, f64, f64)> = self
            .points
            .iter()
            .filter(|p| p.source != PointSource::Field)
            .map(|p| (p.flow_mm3_s, p.extruder_speed, 1.0))
            .collect();
        weighted_linear_fit(&pts)
    }

    pub fn suggest(&self, flow_mm3_s: f64) -> Result<Suggestion, CalError> {
        let fit = self.fit()?;
        let (lo, hi) = self
            .points
            .iter()
            .filter(|p| self.weight(p) > 0.0)
            .fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p.flow_mm3_s), hi.max(p.flow_mm3_s)));
        Ok(Suggestion {
            flow_mm3_s,
            extruder_speed: fit.predict(flow_mm3_s),
            extrapolated: flow_mm3_s < lo || flow_mm3_s > hi,
            uncertainty: 2.0 * fit.rms_error,
        })
    }

    pub fn save_json<P: AsRef<Path>>(&self, path: P) -> Result<(), CalError> {
        let s = serde_json::to_string_pretty(self).map_err(|e| CalError::Parse(e.to_string()))?;
        std::fs::write(path, s).map_err(CalError::Io)
    }

    pub fn load_json<P: AsRef<Path>>(path: P) -> Result<Self, CalError> {
        let s = std::fs::read_to_string(path).map_err(CalError::Io)?;
        serde_json::from_str(&s).map_err(|e| CalError::Parse(e.to_string()))
    }
}

/// Weighted least squares for y = m·x + b. Input is (x, y, weight).
pub fn weighted_linear_fit(pts: &[(f64, f64, f64)]) -> Result<LinearFit, CalError> {
    if pts.len() < 2 {
        return Err(CalError::NotEnoughPoints);
    }
    let sw: f64 = pts.iter().map(|p| p.2).sum();
    let mx = pts.iter().map(|p| p.2 * p.0).sum::<f64>() / sw;
    let my = pts.iter().map(|p| p.2 * p.1).sum::<f64>() / sw;
    let sxx: f64 = pts.iter().map(|p| p.2 * (p.0 - mx).powi(2)).sum();
    let sxy: f64 = pts.iter().map(|p| p.2 * (p.0 - mx) * (p.1 - my)).sum();
    if sxx.abs() < 1e-12 {
        return Err(CalError::AllSameFlow);
    }
    let slope = sxy / sxx;
    let intercept = my - slope * mx;
    let ss_res: f64 = pts.iter().map(|p| p.2 * (p.1 - (slope * p.0 + intercept)).powi(2)).sum();
    let ss_tot: f64 = pts.iter().map(|p| p.2 * (p.1 - my).powi(2)).sum();
    Ok(LinearFit {
        slope,
        intercept,
        r_squared: if ss_tot > 0.0 { 1.0 - ss_res / ss_tot } else { 1.0 },
        rms_error: (ss_res / sw).sqrt(),
        n_points: pts.len(),
    })
}

/// Today's date as YYYY-MM-DD (UTC), without extra dependencies.
pub fn today() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}
