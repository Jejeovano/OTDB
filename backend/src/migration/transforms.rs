use regex::RegexBuilder;
use serde::{Deserialize, Serialize};

use crate::{core::value::CanonicalValue, error::AppError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueTransform {
    Trim,
    Lower,
    Upper,
    ZeroDateToNull,
    StripNulBytes,
    EmptyToNull,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum SplitStrategy {
    Delimiter { delimiter: String },
    CharSlice { ranges: Vec<CharRange> },
    RegexCapture { pattern: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CharRange {
    pub start: usize,
    pub end: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SplitOutputColumn {
    pub name: String,
    pub target_type: String,
    pub is_nullable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ColumnSplitRule {
    pub source_column: String,
    pub strategy: SplitStrategy,
    pub outputs: Vec<SplitOutputColumn>,
    #[serde(default = "default_true")]
    pub keep_source_column: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ColumnMergeRule {
    pub source_columns: Vec<String>,
    pub target_column: String,
    pub target_type: String,
    #[serde(default = "default_true")]
    pub is_nullable: bool,
    #[serde(default)]
    pub separator: String,
    #[serde(default = "default_true")]
    pub skip_null_or_empty: bool,
    #[serde(default = "default_true")]
    pub keep_source_columns: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone)]
pub struct CompiledMergeRule {
    pub rule: ColumnMergeRule,
}

impl CompiledMergeRule {
    pub fn compile(rule: ColumnMergeRule) -> Result<Self, AppError> {
        if rule.source_columns.len() < 2 {
            return Err(AppError::Validation(format!(
                "merge rule for '{}' must select at least two source columns",
                rule.target_column
            )));
        }
        if rule.target_column.trim().is_empty() {
            return Err(AppError::Validation(
                "merge rule target_column cannot be empty".into(),
            ));
        }
        Ok(Self { rule })
    }

    pub fn merge_values(&self, values: &[CanonicalValue]) -> CanonicalValue {
        if !self.rule.skip_null_or_empty {
            let mut parts = Vec::with_capacity(values.len());
            for val in values {
                match val {
                    CanonicalValue::Null => return CanonicalValue::Null,
                    CanonicalValue::String(s) => parts.push(s.clone()),
                    other => parts.push(other.to_display_string()),
                }
            }
            return CanonicalValue::String(parts.join(&self.rule.separator));
        }

        let mut parts = Vec::new();
        for val in values {
            match val {
                CanonicalValue::Null => {}
                CanonicalValue::String(s) if s.is_empty() => {}
                CanonicalValue::String(s) => parts.push(s.clone()),
                other => {
                    let s = other.to_display_string();
                    if !s.is_empty() {
                        parts.push(s);
                    }
                }
            }
        }

        if parts.is_empty() {
            CanonicalValue::Null
        } else {
            CanonicalValue::String(parts.join(&self.rule.separator))
        }
    }
}

#[derive(Debug, Clone)]
pub struct CompiledSplitRule {
    pub rule: ColumnSplitRule,
    compiled_regex: Option<regex::Regex>,
}

impl CompiledSplitRule {
    pub fn compile(rule: ColumnSplitRule) -> Result<Self, AppError> {
        if rule.outputs.is_empty() {
            return Err(AppError::Validation(format!(
                "split rule for '{}' must define at least one output column",
                rule.source_column
            )));
        }

        let compiled_regex = match &rule.strategy {
            SplitStrategy::Delimiter { delimiter } => {
                if delimiter.is_empty() {
                    return Err(AppError::Validation(format!(
                        "delimiter for '{}' cannot be empty",
                        rule.source_column
                    )));
                }
                None
            }
            SplitStrategy::CharSlice { ranges } => {
                if ranges.is_empty() {
                    return Err(AppError::Validation(format!(
                        "char slice ranges for '{}' cannot be empty",
                        rule.source_column
                    )));
                }
                None
            }
            SplitStrategy::RegexCapture { pattern } => {
                let re = RegexBuilder::new(pattern)
                    .size_limit(1 << 20) // 1 MiB compiled NFA limit
                    .build()
                    .map_err(|e| {
                        AppError::Validation(format!(
                            "invalid regex pattern for '{}': {e}",
                            rule.source_column
                        ))
                    })?;
                Some(re)
            }
        };

        Ok(Self {
            rule,
            compiled_regex,
        })
    }

    pub fn split_value(&self, val: &CanonicalValue) -> Vec<CanonicalValue> {
        let count = self.rule.outputs.len();
        let text = match val {
            CanonicalValue::Null => return vec![CanonicalValue::Null; count],
            CanonicalValue::String(s) => s.as_str(),
            other => {
                let owned = other.to_display_string();
                return self.split_str(&owned, count);
            }
        };
        self.split_str(text, count)
    }

    fn split_str(&self, text: &str, count: usize) -> Vec<CanonicalValue> {
        let mut out = vec![CanonicalValue::Null; count];
        match &self.rule.strategy {
            SplitStrategy::Delimiter { delimiter } => {
                for (i, part) in text.splitn(count, delimiter.as_str()).enumerate() {
                    if i < count {
                        out[i] = CanonicalValue::String(part.to_string());
                    }
                }
            }
            SplitStrategy::CharSlice { ranges } => {
                let chars: Vec<char> = text.chars().collect();
                for (i, r) in ranges.iter().take(count).enumerate() {
                    if r.start < chars.len() {
                        let end = r.end.unwrap_or(chars.len()).min(chars.len());
                        if r.start <= end {
                            let sliced: String = chars[r.start..end].iter().collect();
                            out[i] = CanonicalValue::String(sliced);
                        }
                    }
                }
            }
            SplitStrategy::RegexCapture { .. } => {
                if let Some(re) = &self.compiled_regex {
                    if let Some(caps) = re.captures(text) {
                        for (i, slot) in out.iter_mut().enumerate() {
                            if let Some(m) = caps.get(i + 1) {
                                *slot = CanonicalValue::String(m.as_str().to_string());
                            }
                        }
                    }
                }
            }
        }
        out
    }
}

/// Applies chained `ValueTransform`s to a `CanonicalValue`.
pub fn apply_value_transforms(
    mut val: CanonicalValue,
    transforms: &[ValueTransform],
) -> CanonicalValue {
    for t in transforms {
        val = match (t, val) {
            (_, CanonicalValue::Null) => CanonicalValue::Null,
            (ValueTransform::Trim, CanonicalValue::String(s)) => {
                CanonicalValue::String(s.trim().to_string())
            }
            (ValueTransform::Lower, CanonicalValue::String(s)) => {
                CanonicalValue::String(s.to_lowercase())
            }
            (ValueTransform::Upper, CanonicalValue::String(s)) => {
                CanonicalValue::String(s.to_uppercase())
            }
            (ValueTransform::StripNulBytes, CanonicalValue::String(s)) => {
                CanonicalValue::String(s.replace('\0', ""))
            }
            (ValueTransform::StripNulBytes, CanonicalValue::Json(v)) => {
                let cleaned = v.to_string().replace("\\u0000", "").replace('\0', "");
                serde_json::from_str(&cleaned)
                    .map(CanonicalValue::Json)
                    .unwrap_or(CanonicalValue::String(cleaned))
            }
            (ValueTransform::EmptyToNull, CanonicalValue::String(s)) => {
                if s.is_empty() {
                    CanonicalValue::Null
                } else {
                    CanonicalValue::String(s)
                }
            }
            (ValueTransform::ZeroDateToNull, CanonicalValue::String(s)) => {
                if s.starts_with("0000-00-00") {
                    CanonicalValue::Null
                } else {
                    CanonicalValue::String(s)
                }
            }
            (_, other) => other,
        };
    }
    val
}

#[derive(Debug, Clone)]
pub struct ColumnProjectionSpec {
    pub source_index: usize,
    pub transforms: Vec<ValueTransform>,
    pub keep_source: bool,
    pub split: Option<CompiledSplitRule>,
}

#[derive(Debug, Clone)]
pub struct MergeProjectionSpec {
    pub source_indices: Vec<(usize, Vec<ValueTransform>)>,
    pub merge: CompiledMergeRule,
}

/// Projects a source row into target columns by applying per-column transforms, splits, and merges.
pub struct RowProjector {
    specs: Vec<ColumnProjectionSpec>,
    merge_specs: Vec<MergeProjectionSpec>,
}

impl RowProjector {
    #[allow(dead_code)]
    pub fn new(specs: Vec<ColumnProjectionSpec>) -> Self {
        Self {
            specs,
            merge_specs: Vec::new(),
        }
    }

    pub fn with_merges(
        specs: Vec<ColumnProjectionSpec>,
        merge_specs: Vec<MergeProjectionSpec>,
    ) -> Self {
        Self { specs, merge_specs }
    }

    pub fn project_row(&self, source_row: &[CanonicalValue]) -> Vec<CanonicalValue> {
        let mut out = Vec::with_capacity(self.specs.len() + self.merge_specs.len());
        for spec in &self.specs {
            let raw = source_row
                .get(spec.source_index)
                .cloned()
                .unwrap_or(CanonicalValue::Null);
            let transformed = apply_value_transforms(raw, &spec.transforms);

            if spec.keep_source {
                out.push(transformed.clone());
            }
            if let Some(split) = &spec.split {
                out.extend(split.split_value(&transformed));
            }
        }
        for m in &self.merge_specs {
            let vals: Vec<CanonicalValue> = m
                .source_indices
                .iter()
                .map(|(idx, transforms)| {
                    let raw = source_row
                        .get(*idx)
                        .cloned()
                        .unwrap_or(CanonicalValue::Null);
                    apply_value_transforms(raw, transforms)
                })
                .collect();
            out.push(m.merge.merge_values(&vals));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_delimiter_and_regex_capture_splits() {
        let delim = CompiledSplitRule::compile(ColumnSplitRule {
            source_column: "full_name".into(),
            strategy: SplitStrategy::Delimiter {
                delimiter: ", ".into(),
            },
            outputs: vec![
                SplitOutputColumn {
                    name: "last".into(),
                    target_type: "TEXT".into(),
                    is_nullable: true,
                },
                SplitOutputColumn {
                    name: "first".into(),
                    target_type: "TEXT".into(),
                    is_nullable: true,
                },
            ],
            keep_source_column: false,
        })
        .unwrap();

        let res = delim.split_value(&CanonicalValue::String("Doe, John".into()));
        assert_eq!(
            res,
            vec![
                CanonicalValue::String("Doe".into()),
                CanonicalValue::String("John".into()),
            ]
        );

        let re = CompiledSplitRule::compile(ColumnSplitRule {
            source_column: "phone".into(),
            strategy: SplitStrategy::RegexCapture {
                pattern: r"^(\+\d+)-(\d+)$".into(),
            },
            outputs: vec![
                SplitOutputColumn {
                    name: "cc".into(),
                    target_type: "TEXT".into(),
                    is_nullable: true,
                },
                SplitOutputColumn {
                    name: "num".into(),
                    target_type: "TEXT".into(),
                    is_nullable: true,
                },
            ],
            keep_source_column: true,
        })
        .unwrap();

        let re_res = re.split_value(&CanonicalValue::String("+1-5551234".into()));
        assert_eq!(
            re_res,
            vec![
                CanonicalValue::String("+1".into()),
                CanonicalValue::String("5551234".into()),
            ]
        );
    }

    #[test]
    fn test_value_transforms_nul_and_zero_date() {
        let nul = apply_value_transforms(
            CanonicalValue::String("abc\0def".into()),
            &[ValueTransform::StripNulBytes],
        );
        assert_eq!(nul, CanonicalValue::String("abcdef".into()));

        let zd = apply_value_transforms(
            CanonicalValue::String("0000-00-00 00:00:00".into()),
            &[ValueTransform::ZeroDateToNull],
        );
        assert_eq!(zd, CanonicalValue::Null);
    }

    #[test]
    fn test_column_merge_rule_and_projector() {
        let compiled = CompiledMergeRule::compile(ColumnMergeRule {
            source_columns: vec!["first_name".into(), "last_name".into()],
            target_column: "full_name".into(),
            target_type: "TEXT".into(),
            is_nullable: true,
            separator: " ".into(),
            skip_null_or_empty: true,
            keep_source_columns: false,
        })
        .unwrap();

        let merged = compiled.merge_values(&[
            CanonicalValue::String("Jane".into()),
            CanonicalValue::String("Doe".into()),
        ]);
        assert_eq!(merged, CanonicalValue::String("Jane Doe".into()));

        let partial =
            compiled.merge_values(&[CanonicalValue::String("Jane".into()), CanonicalValue::Null]);
        assert_eq!(partial, CanonicalValue::String("Jane".into()));

        let projector = RowProjector::with_merges(
            vec![],
            vec![MergeProjectionSpec {
                source_indices: vec![(0, vec![ValueTransform::Trim]), (1, vec![])],
                merge: compiled,
            }],
        );
        let row = projector.project_row(&[
            CanonicalValue::String("  Jane  ".into()),
            CanonicalValue::String("Doe".into()),
        ]);
        assert_eq!(row, vec![CanonicalValue::String("Jane Doe".into())]);
    }
}
