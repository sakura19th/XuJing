//! craft_types
use super::*;


pub fn load_craft_types(config_dir: &Path) -> Result<Vec<CraftTypeDef>, EvolutionError> {
    let path = config_dir.join("craft_types.json");
    let raw = std::fs::read_to_string(&path)
        .map_err(|e| EvolutionError::Message(format!("无法读取 {}：{e}", path.display())))?;
    #[derive(Deserialize)]
    struct File {
        types: Vec<CraftTypeDef>,
    }
    let f: File = serde_json::from_str(&raw)
        .map_err(|e| EvolutionError::Message(format!("craft_types.json 解析失败：{e}")))?;
    Ok(f.types)
}

pub fn default_craft_types() -> Vec<CraftTypeDef> {
    vec![
        CraftTypeDef {
            id: "writing_style".into(),
            description: "文风九维；表 crafts_writing_styles".into(),
        },
        CraftTypeDef {
            id: "shuangdian".into(),
            description: "爽点十二维；表 crafts_shuangdian；extractor_shuangdian".into(),
        },
        CraftTypeDef {
            id: "character".into(),
            description: "人物塑造；表 crafts_character；extractor_character".into(),
        },
        CraftTypeDef {
            id: "foreshadowing".into(),
            description: "伏笔；表 crafts_foreshadowing（预留）".into(),
        },
        CraftTypeDef {
            id: "outline_master".into(),
            description: "总纲技法；表 crafts_outline_master".into(),
        },
        CraftTypeDef {
            id: "outline_volume_chapter".into(),
            description: "卷章大纲技法；表 crafts_outline_volume_chapter".into(),
        },
        CraftTypeDef {
            id: "outline_beats".into(),
            description: "细纲技法；表 crafts_outline_beats".into(),
        },
    ]
}

pub fn list_extractor_novels(extractor_dir: &Path) -> Result<Vec<PathBuf>, EvolutionError> {
    if !extractor_dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    let entries = std::fs::read_dir(extractor_dir).map_err(|e| {
        EvolutionError::Message(format!("无法读取 {}：{e}", extractor_dir.display()))
    })?;
    for ent in entries.flatten() {
        let p = ent.path();
        if !p.is_file() {
            continue;
        }
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if name.eq_ignore_ascii_case("readme.txt") {
            continue;
        }
        let ext = p
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();
        if ext == "txt" || ext == "md" || ext == "markdown" {
            out.push(p);
        }
    }
    out.sort();
    Ok(out)
}

