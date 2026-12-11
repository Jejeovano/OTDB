use crate::core::schema::EngineKind;

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct CharsetWarning {
    pub scope: String,
    pub source_charset: String,
    pub target_charset: String,
    pub message: String,
}

/// Analyzes source vs target charset/collation choices and emits narrowing data-loss warnings.
pub struct CharsetAnalyzer;

impl CharsetAnalyzer {
    pub fn check_narrowing(
        scope: &str,
        source_charset: Option<&str>,
        target_engine: EngineKind,
        target_charset: Option<&str>,
    ) -> Option<CharsetWarning> {
        let src = source_charset
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())?;
        let dst = target_charset
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| default_target_charset(target_engine).to_string());

        let src_is_unicode = is_full_unicode(&src);
        let dst_is_narrow = is_narrow_charset(&dst);

        if src_is_unicode && dst_is_narrow {
            return Some(CharsetWarning {
                scope: scope.to_string(),
                source_charset: src.clone(),
                target_charset: dst.clone(),
                message: format!(
                    "{scope}: migrating from '{src}' to narrower charset '{dst}' may corrupt or truncate multi-byte Unicode / emoji characters"
                ),
            });
        }

        if src == "utf8mb4" && dst == "utf8mb3" {
            return Some(CharsetWarning {
                scope: scope.to_string(),
                source_charset: src,
                target_charset: dst,
                message: format!(
                    "{scope}: migrating from 'utf8mb4' to 'utf8mb3' drops 4-byte Unicode characters (emojis, supplementary CJK)"
                ),
            });
        }

        None
    }

    #[allow(dead_code)]
    pub fn default_charset_for_engine(engine: EngineKind) -> &'static str {
        default_target_charset(engine)
    }
}

fn default_target_charset(engine: EngineKind) -> &'static str {
    match engine {
        EngineKind::Postgres => "UTF8",
        EngineKind::Mysql | EngineKind::Mariadb => "utf8mb4",
        EngineKind::Sqlite => "UTF-8",
    }
}

fn is_full_unicode(cs: &str) -> bool {
    matches!(cs, "utf8mb4" | "utf8" | "utf-8" | "utf16" | "utf32")
}

fn is_narrow_charset(cs: &str) -> bool {
    matches!(
        cs,
        "latin1" | "ascii" | "sql_ascii" | "cp1252" | "iso88591" | "iso-8859-1" | "swe7"
    )
}
