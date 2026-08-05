//! Agent 工具包装。
use super::*;

/// Agent 工具：生成地球人物姓名。
pub struct GenerateEarthNameTool;

#[async_trait]
impl Tool for GenerateEarthNameTool {
    fn name(&self) -> &str {
        EARTH_NAME_TOOL
    }

    fn description(&self) -> &str {
        "生成本地地球人名。locale 选语种；外语先出原文再音译中文。拟写入 name 用 zh，原文可放 aliases。架空/异界名勿调。"
    }

    fn schema(&self) -> Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "locale": {
                    "type": "string",
                    "description": "语种：zh_CN / en_US / ja_JP / ko_KR / fr_FR / de_DE / ru_RU / es_ES（未知回退 en_US）"
                },
                "gender": {
                    "type": "string",
                    "description": "any | male | female（默认 any）"
                },
                "count": {
                    "type": "integer",
                    "description": "生成数量 1..=20（默认 1）"
                },
                "exclude": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "已占用姓名（避免撞名）"
                },
                "summary": { "type": "string" }
            }
        })
    }

    fn kind(&self) -> ToolKind {
        ToolKind::Read
    }

    async fn invoke(&self, args: Value) -> Result<ToolResult, ToolError> {
        let locale = args
            .get("locale")
            .and_then(|v| v.as_str())
            .unwrap_or("zh_CN");
        let gender = GenderFilter::parse(
            args.get("gender")
                .and_then(|v| v.as_str())
                .unwrap_or("any"),
        );
        let count = args
            .get("count")
            .and_then(|v| v.as_u64())
            .unwrap_or(1) as usize;
        let exclude: Vec<String> = args
            .get("exclude")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();

        let names = generate_earth_names(locale, gender, count, &exclude);
        let locale_norm = normalize_locale(locale);
        let rows: Vec<Value> = names
            .iter()
            .map(|n| {
                serde_json::json!({
                    "zh": n.zh,
                    "native": n.native,
                    "locale": n.locale,
                    "gender": n.gender,
                })
            })
            .collect();

        Ok(ToolResult {
            summary: format!(
                "调用了 {EARTH_NAME_TOOL} · {locale_norm} · {} 个",
                names.len()
            ),
            data: serde_json::json!({
                "count": names.len(),
                "locale": locale_norm,
                "names": rows,
            }),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zh_cn_looks_chinese() {
        let names = generate_earth_names("zh_CN", GenderFilter::Male, 5, &[]);
        assert_eq!(names.len(), 5);
        for n in &names {
            assert_eq!(n.zh, n.native);
            assert!(n.zh.chars().count() >= 2);
            assert!(n.zh.chars().all(|c| !c.is_ascii_alphabetic()));
        }
    }

    #[test]
    fn en_us_has_native_and_zh() {
        let names = generate_earth_names("en_US", GenderFilter::Female, 3, &[]);
        assert_eq!(names.len(), 3);
        for n in &names {
            assert!(!n.native.is_empty());
            assert!(!n.zh.is_empty());
            assert_ne!(n.zh, n.native);
            assert!(n.zh.contains('·'), "expected middot in {}", n.zh);
            assert!(n.native.contains(' '));
        }
    }

    #[test]
    fn exclude_avoids_collision() {
        let first = generate_earth_names("zh_CN", GenderFilter::Any, 1, &[]);
        assert_eq!(first.len(), 1);
        let hit = first[0].zh.clone();
        let more = generate_earth_names("zh_CN", GenderFilter::Any, 10, &[hit.clone()]);
        assert!(more.iter().all(|n| n.zh != hit));
    }

    #[test]
    fn count_clamped() {
        let zeroish = generate_earth_names("en_US", GenderFilter::Any, 0, &[]);
        assert_eq!(zeroish.len(), 1);
        let many = generate_earth_names("en_US", GenderFilter::Any, 100, &[]);
        assert_eq!(many.len(), 20);
    }

    #[test]
    fn unknown_locale_falls_back_en() {
        let names = generate_earth_names("xx_YY", GenderFilter::Male, 1, &[]);
        assert_eq!(names[0].locale, "en_US");
    }

    #[test]
    fn transliterate_known_words() {
        assert_eq!(transliterate_word("John"), "约翰");
        assert_eq!(transliterate_word("Smith"), "史密斯");
    }

    #[tokio::test]
    async fn tool_invoke_ok() {
        let tool = GenerateEarthNameTool;
        let r = tool
            .invoke(serde_json::json!({
                "locale": "ja_JP",
                "gender": "female",
                "count": 2
            }))
            .await
            .unwrap();
        assert!(r.summary.contains(EARTH_NAME_TOOL));
        assert_eq!(r.data["count"], 2);
    }
}
