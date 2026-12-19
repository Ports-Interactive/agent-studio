//! Apply only fields edited on this tab to the latest committed preference
//! body. The last writer wins a conflict on the same setting. Lists are
//! values, e.g. an exclusion list is replaced as one deliberate selection.
use serde_json::Value;

pub(super) fn apply(before: &Value, after: &Value, current: &mut Value) {
    if before == after {
        return;
    }
    if let (Some(prior), Some(next), Some(target)) = (
        before.as_object(),
        after.as_object(),
        current.as_object_mut(),
    ) {
        for key in prior.keys() {
            if !next.contains_key(key) {
                target.remove(key);
            }
        }
        for (key, value) in next {
            if prior.get(key) == Some(value) {
                continue;
            }
            if let Some(item) = target.get_mut(key) {
                if let Some(original) = prior.get(key) {
                    apply(original, value, item);
                } else if item.is_object() && value.is_object() {
                    apply(&Value::Object(Default::default()), value, item);
                } else {
                    *item = value.clone();
                }
            } else {
                target.insert(key.clone(), value.clone());
            }
        }
    } else {
        *current = after.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn changing_one_model_does_not_erase_another_tabs_settings() {
        let before = json!({"modelByProvider":{"claude":"prior","codex":"a"},"balanceAccounts":true,"local":true});
        let after = json!({"modelByProvider":{"claude":"prior","codex":"b"},"balanceAccounts":true,"connectionByProvider":{"codex":"new"}});
        let mut current = json!({"modelByProvider":{"claude":"later","codex":"a"},"local":true,"balanceExcludedConnections":["one"],"connectionByProvider":{"claude":"other"}});
        apply(&before, &after, &mut current);
        assert_eq!(
            current,
            json!({"modelByProvider":{"claude":"later","codex":"b"},"balanceExcludedConnections":["one"],"connectionByProvider":{"claude":"other","codex":"new"}})
        );
    }
    #[test]
    fn remove_and_replace_settings_without_confusing_null_and_absence() {
        let before = json!({"balanceAccounts":true,"balanceExcludedConnections":["one","two"],"removed":null});
        let after = json!({"balanceExcludedConnections":["one"],"new":null});
        let mut current = json!({"balanceAccounts":true,"balanceExcludedConnections":["three"],"removed":null,"other":1});
        apply(&before, &after, &mut current);
        assert_eq!(
            current,
            json!({"balanceExcludedConnections":["one"],"new":null,"other":1})
        );
    }
}
