use anyhow::{Context, Result};
use std::fs;
use std::path::Path;
use xujing_db::{open_db, ProjectRepo, WorldbuildState};

use crate::config::{ensure_default_llm_config, ensure_global_dir, global_dir, write_default_config};

pub fn init_project(path: &Path, name: &str) -> Result<()> {
    fs::create_dir_all(path).with_context(|| format!("create {}", path.display()))?;
    let xujing_dir = path.join(".xujing");
    fs::create_dir_all(&xujing_dir)?;

    write_default_config(path, name)?;

    // 项目指令占位
    write_if_missing(
        &path.join("PROJECT.md"),
        &format!("# {name}\n\n本书的硬约束与目标读者在此填写。\n"),
    )?;
    write_if_missing(
        &path.join("WORLD.md"),
        "# 世界观\n\n地名、势力、规则等硬设定。\n",
    )?;
    write_if_missing(
        &path.join("NARRATIVE.md"),
        "# 叙事约束\n\n视角、忌讳。\n文风以项目根 style_reference.txt 与默认中国网文为准（技法为辅）。\n",
    )?;

    write_if_missing(
        &path.join("style_reference.txt"),
        "【文风硬参考 · style_reference.txt】\n\
把想模仿的范文片段、节奏感/画面感/对话温度/情绪氛围描述粘贴到本文件。\n\
\n\
优先级：抗AI（body_deai）> 本文件 > 库内文风技法 > 内置中国网文默认。\n\
正文/润色/审计/文风提取凡涉文风均硬加载本文件；与技法冲突时听本文件。\n\
本文件可为空：空或未写实质内容时，走默认中国网文。\n\
（删除本段说明后，直接写你的参考内容即可。）\n",
    )?;

    // 技法研究：参考小说目录
    let extractor_dir = path.join("extractor");
    fs::create_dir_all(&extractor_dir)?;
    write_if_missing(
        &extractor_dir.join("README.txt"),
        "把要学习的参考小说（.txt 或 .md，UTF-8）放进本目录，然后在会话里执行：\n\
/extract          列出本目录文件\n\
/extract run      仅有一个文件时自动分析文风\n\
/extract run 文件名.txt\n\
\n\
切分：先按「第N章」拆开，再按 xujing.toml [extractor] chunk_tokens（默认 100000）装箱。\n\
提取在后台进行，Esc 可取消。\n\
\n\
文风日常参考请用项目根 style_reference.txt（硬加载），不必先 extract。\n",
    )?;

    // 项目参考文档：世界观/设定等按需阅读
    let reference_dir = path.join("reference");
    fs::create_dir_all(&reference_dir)?;
    write_if_missing(
        &reference_dir.join("README.txt"),
        "【项目参考文档 · reference/】\n\
把世界观、势力、时间线、角色设定等参考文档（.txt / .md / .html，UTF-8，GBK 亦可）直接放进本目录。\n\
html 会自动去除标签后读取。\n\
\n\
上下文会自动注入本目录的轻量清单（文件名 + 首行摘要）；\n\
模型在你提及或写作需要时，会调用 reference_read 读取对应文档全文并分析。\n\
清单会排除本 README.txt。\n\
（删除本段说明后，放入你的参考文档即可。）\n",
    )?;

    // 全局指令 + LLM profiles 占位
    let g = ensure_global_dir()?;
    write_if_missing(
        &g.join("AGENTS.md"),
        "# 虚静全局写作偏好\n\n跨项目的个人禁忌。\n默认文风以各项目 style_reference.txt + 中国网文默认为准。\n",
    )?;
    ensure_default_llm_config()?;

    let db_path = xujing_dir.join("world.db");
    let conn = open_db(&db_path).context("open sqlite")?;
    let repo = ProjectRepo::new(&conn);
    let project = repo
        .create_project(name, path.to_string_lossy().as_ref())
        .context("insert project")?;
    // 不预置「开场」「主角」占位，也不预置示例技法；技法由 /extract 入库。
    repo.upsert_worldbuild_state(&WorldbuildState {
        project_id: project.id.clone(),
        status: "in_progress".into(),
        progress_json: "{}".into(),
    })
    .context("worldbuild_state")?;

    // 记录项目 id，便于后续加载
    fs::write(
        xujing_dir.join("project_id"),
        project.id.as_bytes(),
    )?;

    let _ = global_dir(); // 确保路径约定可见
    Ok(())
}

fn write_if_missing(path: &Path, content: &str) -> Result<()> {
    if !path.exists() {
        fs::write(path, content)?;
    }
    Ok(())
}
