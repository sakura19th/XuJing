//! export
use super::*;

impl<'a> GlobalCraftsRepo<'a> {

    pub fn export_bundle(&self, domain: Option<&str>) -> Result<GlobalCraftsExport, DbError> {
        let effects = self.list_effects(domain, None, 500, 0)?;
        let mut out = Vec::new();
        for e in effects {
            let variants = self.list_variants(&e.id)?;
            out.push(GcEffectWithVariants {
                effect: e,
                variants,
            });
        }
        Ok(GlobalCraftsExport {
            format: EXPORT_FORMAT.into(),
            effects: out,
        })
    }
}
