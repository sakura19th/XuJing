use crate::{AssembleRequest, AssembledContext, ContextAssembler, ContextError};
use async_trait::async_trait;

pub struct StubAssembler;

#[async_trait]
impl ContextAssembler for StubAssembler {
    fn name(&self) -> &str {
        "stub"
    }

    async fn assemble(&self, req: AssembleRequest) -> Result<AssembledContext, ContextError> {
        Ok(AssembledContext {
            system_prompt: "你是虚静的叙事引擎：只输出叙事正文。".into(),
            scene_description: "（stub 场景）尚未从 SQL 装载。".into(),
            characters_block: "（stub）无角色。".into(),
            events_block: "（stub）无近期事件。".into(),
            crafts_block: "（stub）无技法。".into(),
            style_reference_block: "（stub）文风参考未加载。".into(),
            reference_block: "（stub）项目参考文档未注入。".into(),
            lore_block: "（stub）无设定。".into(),
            reverse_block: "（stub）不注入；参考蓝本请 db_query scope=reverse。".into(),
            worldbuild_block: "（stub）无建设定进度。".into(),
            outline_block: "（stub）无大纲。".into(),
            optional_slots_block: "（stub）可选槽未注入。".into(),
            writing_block: "（stub）无写作进度。".into(),
            current_chapter_block: "（stub）无当前章。".into(),
            prev_chapters_block: "（stub）无前文。".into(),
            world_delta_block: "（stub）无世界增量。".into(),
            maintain_scan_block: "（stub）无体检。".into(),
            relationships_block: "（stub）无关系。".into(),
            character_bible: "（stub）人物技法未注入。".into(),
            shuangdian: "（stub）爽点技法未注入。".into(),
            schema_card: xujing_db::schema_card_for_agent(&req.agent_id),
            project_instructions: req.project_instructions,
            truncated: false,
            trimmed_note: String::new(),
        })
    }
}
