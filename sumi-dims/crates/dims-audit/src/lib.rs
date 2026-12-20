//! The auditor of sumi-dims.
//!
//! Its only job is to decide whether the results are coherent, with formulas and constants of its own. The rules of this crate:
//!
//! * it reads the *data* of the results (bars, stirrups, spacings, forces, schedule) and never calls the design functions of
//!   `dims-core` (no `section`, `rebar`, `rules`, `columns::choose`...): a mistake in those cannot hide here;
//! * the constants of the normative are typed again in [`norm`], from the text of CIRSOC 201-2005 and not from `CodeSet`
//!   (only the rule set's own parameters, such as fy and the bar sizes, are taken from it, because they are the input);
//! * a finding is a sentence a person can check by hand: what was expected, what was found, which clause.
//!
//! Coverage (what is audited, what is not) is part of every report.

pub mod norm;
mod beams;
mod columns;
mod forces;
mod slabs;
mod weights;

use dims_core::analysis::Analysis;
use dims_core::code::CodeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Pass,
    /// Coherent but close to a limit, or a difference worth a look.
    Warn,
    /// The results contradict the normative or each other.
    Fail,
}

#[derive(Debug, Clone)]
pub struct Finding {
    pub severity: Severity,
    /// beams, slabs, columns, forces, schedule
    pub area: &'static str,
    /// Which item ("V3 span 1").
    pub item: String,
    pub clause: String,
    pub message: String,
}

#[derive(Debug, Clone, Default)]
pub struct Report {
    /// Rule set and standards the audit used.
    pub header: Vec<String>,
    /// Warnings and failures; what passed is only counted, by area.
    pub findings: Vec<Finding>,
    pub passes: std::collections::BTreeMap<String, usize>,
    /// What was checked, with how many items, and what was not.
    pub coverage: Vec<String>,
}

impl Report {
    pub fn count(&self, s: Severity) -> usize {
        match s {
            Severity::Pass => self.passes.values().sum(),
            _ => self.findings.iter().filter(|f| f.severity == s).count(),
        }
    }

    /// The report as text.
    pub fn text(&self) -> String {
        let mut s = String::new();
        for h in &self.header {
            s += &format!("{h}\n");
        }
        s += &format!("\nAUDIT: {} pass, {} warnings, {} failures\n\n", self.count(Severity::Pass), self.count(Severity::Warn), self.count(Severity::Fail));
        for (area, n) in &self.passes {
            s += &format!("[pass] {area}: {n} checks\n");
        }
        for f in &self.findings {
            let tag = match f.severity {
                Severity::Pass => "pass",
                Severity::Warn => "WARN",
                Severity::Fail => "FAIL",
            };
            s += &format!("[{tag}] {}: {} ({}) {}\n", f.area, f.item, f.clause, f.message);
        }
        s += "\nCoverage\n";
        for c in &self.coverage {
            s += &format!("  - {c}\n");
        }
        s
    }
}

pub(crate) struct Ctx<'a> {
    pub code: &'a CodeSet,
    pub out: Vec<Finding>,
    pub passes: std::collections::BTreeMap<String, usize>,
}

impl Ctx<'_> {
    pub fn add(&mut self, severity: Severity, area: &'static str, item: &str, clause: &str, message: String) {
        if severity == Severity::Pass {
            *self.passes.entry(area.to_string()).or_default() += 1;
            return;
        }
        self.out.push(Finding { severity, area, item: item.into(), clause: clause.into(), message });
    }

    /// A check of `demand <= capacity`: fail above 1, warn above 0,95.
    pub fn le(&mut self, area: &'static str, item: &str, clause: &str, what: &str, demand: f64, capacity: f64, unit: &str) {
        let r = demand / capacity;
        let sev = if !r.is_finite() || r > 1.0 + 1e-9 { Severity::Fail } else if r > 0.95 { Severity::Warn } else { Severity::Pass };
        self.add(sev, area, item, clause, format!("{what}: {demand:.1} {unit} against {capacity:.1} {unit} ({r:.2})"));
    }
}

/// Audits the results of an analysis.
pub fn audit(a: &Analysis, code: &CodeSet) -> Report {
    let mut cx = Ctx { code, out: Vec::new(), passes: Default::default() };
    let mut coverage = Vec::new();
    forces::check(&mut cx, a, &mut coverage);
    beams::check(&mut cx, a, &mut coverage);
    slabs::check(&mut cx, a, &mut coverage);
    columns::check(&mut cx, a, &mut coverage);
    weights::check(&mut cx, a, &mut coverage);
    coverage.push("not audited: steel joints (shear tabs, end plates, base plates), development and lap lengths, deflections, torsion".into());
    coverage.push("the demand of beams and columns is read from the diagrams of the analysis (checked for consistency in 'forces'); the load combinations are those of the analysis".into());
    let mut header = dims_core::report::header(code);
    header.push("Audited by dims-audit with its own constants (CIRSOC 201-2005 chapters 7, 9, 10, 11 and 13) and its own formulas".into());
    Report { header, findings: cx.out, passes: cx.passes, coverage }
}
