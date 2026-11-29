//! Reading a game definition written for an older schema: each schema's upgrade to the next
//! is applied to the definition as read, one at a time, before it is checked. The file
//! itself is left as it is; a data folder upgrade (`umm_store::migrate`) may rewrite
//! the definitions in the data folder, so that what UMM later edits in them is current.
//!
//! Adding a schema: raise [`crate::SCHEMA_VERSION`] and add its step to [`SCHEMA_STEPS`].
//! Only what an older UMM would misread needs a new schema; a new optional field does not.

use crate::GameDefError;
use toml::Table;

/// One schema's upgrade of a definition (its TOML) to the next.
pub struct SchemaStep {
    /// The schema it upgrades from, to the next one.
    pub from: u32,
    pub run: fn(&mut Table) -> Result<(), String>,
}

/// Every step, oldest first. Schema 1 is the first, so there are none yet.
pub static SCHEMA_STEPS: &[SchemaStep] = &[];

/// Brings a definition's TOML from its `schema` up to `to` with `steps`. A newer schema than
/// `to`, or one with no way up, is refused.
pub fn upgrade(table: &mut Table, to: u32, steps: &[SchemaStep]) -> Result<(), GameDefError> {
    let schema = match table.get("schema") {
        Some(toml::Value::Integer(n)) => u32::try_from(*n).unwrap_or(0),
        // Missing or not a number: left for the parser to say so.
        _ => return Ok(()),
    };
    if schema > to || schema < 1 {
        return Err(GameDefError::Schema(schema));
    }
    for from in schema..to {
        let step = steps
            .iter()
            .find(|s| s.from == from)
            .ok_or(GameDefError::Schema(schema))?;
        (step.run)(table)
            .map_err(|e| GameDefError::Unsupported(format!("upgrading from schema {from}: {e}")))?;
        table.insert("schema".into(), toml::Value::Integer(i64::from(from + 1)));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rename_marker(t: &mut Table) -> Result<(), String> {
        if let Some(toml::Value::Table(detect)) = t.get_mut("detect") {
            if let Some(v) = detect.remove("exe_marker") {
                detect.insert("marker".into(), v);
            }
        }
        Ok(())
    }

    const STEPS: &[SchemaStep] = &[SchemaStep {
        from: 1,
        run: rename_marker,
    }];

    #[test]
    fn an_older_definition_is_brought_up_to_date() {
        let mut t: Table =
            toml::from_str("schema = 1\n[detect]\nexe_marker = \"Game.exe\"\n").unwrap();
        upgrade(&mut t, 2, STEPS).unwrap();
        assert_eq!(t["schema"].as_integer(), Some(2));
        assert_eq!(t["detect"]["marker"].as_str(), Some("Game.exe"));
        // Current and newer ones.
        let mut t: Table = toml::from_str("schema = 2").unwrap();
        upgrade(&mut t, 2, STEPS).unwrap();
        let mut t: Table = toml::from_str("schema = 3").unwrap();
        assert!(matches!(
            upgrade(&mut t, 2, STEPS),
            Err(GameDefError::Schema(3))
        ));
        // No way up.
        let mut t: Table = toml::from_str("schema = 1").unwrap();
        assert!(upgrade(&mut t, 3, STEPS).is_err());
    }
}
