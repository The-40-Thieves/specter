//! Built-in **28 Modernization Templates** and **9 Industry Compliance Frameworks**
//! (plus general security/privacy frameworks and coverage-band scoring).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize)]
pub struct ModernizationTemplate {
    pub id: &'static str,
    pub name: &'static str,
    pub category: &'static str,
    pub source_stack: &'static str,
    pub target_stack: &'static str,
    pub strategy: &'static str,
    pub object_mappings: &'static [&'static str],
    pub quality_gates: &'static [&'static str],
    pub prompt_overlay: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct IndustryFramework {
    pub id: &'static str,
    pub name: &'static str,
    pub industry: &'static str,
    pub standards: &'static [&'static str],
    pub required_controls: &'static [&'static str],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FrameworkCoverage {
    pub framework_id: String,
    pub name: String,
    pub industry: String,
    pub coverage_pct: u32,
    pub band: String,
    pub matched_controls: Vec<String>,
    pub missing_controls: Vec<String>,
}

mod templates;
pub use templates::builtin_modernization_templates;

/// Returns the 9 built-in compliance frameworks.
#[must_use]
pub fn builtin_industry_frameworks() -> Vec<IndustryFramework> {
    vec![
        IndustryFramework {
            id: "healthcare",
            name: "Healthcare",
            industry: "Healthcare & Life Sciences",
            standards: &["HIPAA", "HITECH", "HL7/FHIR"],
            required_controls: &["auth", "encryption", "audit", "pii_masking", "retention"],
        },
        IndustryFramework {
            id: "banking",
            name: "Banking / Finance",
            industry: "Financial Services",
            standards: &["PCI-DSS", "SOX", "GLBA", "AML/KYC"],
            required_controls: &[
                "auth",
                "tenant_isolation",
                "encryption",
                "audit",
                "immutability",
                "secrets",
            ],
        },
        IndustryFramework {
            id: "insurance",
            name: "Insurance",
            industry: "Insurance",
            standards: &["SOX", "Solvency II", "NAIC"],
            required_controls: &["auth", "audit", "retention", "encryption"],
        },
        IndustryFramework {
            id: "government",
            name: "Government / Public Sector",
            industry: "Public Sector",
            standards: &["FedRAMP", "FISMA", "NIST 800-53"],
            required_controls: &[
                "auth",
                "tenant_isolation",
                "encryption",
                "audit",
                "pqc",
                "allowlist",
            ],
        },
        IndustryFramework {
            id: "retail",
            name: "Retail / E-Commerce",
            industry: "Retail",
            standards: &["PCI-DSS", "CCPA", "WCAG 2.2 AA"],
            required_controls: &["auth", "pii_masking", "secrets", "accessibility"],
        },
        IndustryFramework {
            id: "energy",
            name: "Energy / Utilities",
            industry: "Energy & Critical Infra",
            standards: &["NERC CIP", "ICS/SCADA"],
            required_controls: &["auth", "allowlist", "audit", "immutability"],
        },
        IndustryFramework {
            id: "manufacturing",
            name: "Manufacturing / IoT",
            industry: "Manufacturing",
            standards: &["IEC 62443", "ISO 27001"],
            required_controls: &["auth", "allowlist", "secrets", "encryption"],
        },
        IndustryFramework {
            id: "telecom",
            name: "Telecom",
            industry: "Telecommunications",
            standards: &["CPNI", "5G Security", "ISO 27001"],
            required_controls: &["auth", "pii_masking", "tenant_isolation", "audit"],
        },
        IndustryFramework {
            id: "automotive",
            name: "Automotive / Vehicles",
            industry: "Automotive & Mobility",
            standards: &[
                "ISO 26262",
                "MISRA C/C++",
                "ASPICE",
                "AUTOSAR",
                "ISO/SAE 21434",
                "UNECE R155",
            ],
            required_controls: &["auth", "audit", "immutability", "pqc", "traceability"],
        },
    ]
}

/// Compute framework coverage percentages and traffic-light bands (`green`/`amber`/`red`).
#[must_use]
pub fn compute_framework_coverage(enabled_controls: &[String]) -> Vec<FrameworkCoverage> {
    let lower: Vec<String> = enabled_controls
        .iter()
        .map(|c| c.to_ascii_lowercase())
        .collect();
    builtin_industry_frameworks()
        .into_iter()
        .map(|fw| {
            let mut matched = Vec::new();
            let mut missing = Vec::new();
            for ctrl in fw.required_controls {
                if lower.iter().any(|e| e == *ctrl) {
                    matched.push((*ctrl).to_string());
                } else {
                    missing.push((*ctrl).to_string());
                }
            }
            let total = fw.required_controls.len().max(1);
            let pct = ((matched.len() * 100) / total) as u32;
            let band = if pct >= 80 {
                "green"
            } else if pct >= 50 {
                "amber"
            } else {
                "red"
            };
            FrameworkCoverage {
                framework_id: fw.id.to_string(),
                name: fw.name.to_string(),
                industry: fw.industry.to_string(),
                coverage_pct: pct,
                band: band.to_string(),
                matched_controls: matched,
                missing_controls: missing,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_contains_28_templates_and_9_frameworks() {
        assert_eq!(builtin_modernization_templates().len(), 28);
        assert_eq!(builtin_industry_frameworks().len(), 9);
    }
}
