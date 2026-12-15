pub(super) struct EnrichmentRule {
    prefixes: &'static [&'static str],
    pub metadata: &'static [&'static str],
    pub source_integration_type: Option<&'static str>,
}

pub(super) const ENRICHMENT_RULES: &[EnrichmentRule] = &[EnrichmentRule {
    prefixes: &["/aws/rds/"],
    metadata: &["cw.log.group", "cw.log.stream", "cw.owner", "cw.region"],
    source_integration_type: Some("db-logs"),
}];

pub(super) fn resolve<'a>(group: &str, rules: &'a [EnrichmentRule]) -> Option<&'a EnrichmentRule> {
    rules
        .iter()
        .flat_map(|rule| rule.prefixes.iter().map(move |prefix| (prefix, rule)))
        .filter(|(prefix, _)| group.starts_with(**prefix))
        .max_by_key(|(prefix, _)| prefix.len())
        .map(|(_, rule)| rule)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn longest_prefix_wins_across_shared_prefixes() {
        let rules = [
            EnrichmentRule {
                prefixes: &["/a/db/", "/b/"],
                metadata: &["cw.owner"],
                source_integration_type: Some("db"),
            },
            EnrichmentRule {
                prefixes: &["/a/"],
                metadata: &["cw.region"],
                source_integration_type: None,
            },
        ];
        for group in ["/a/db/log", "/b/log"] {
            assert_eq!(
                resolve(group, &rules).unwrap().source_integration_type,
                Some("db")
            );
        }
        assert_eq!(resolve("/a/log", &rules).unwrap().metadata, &["cw.region"]);
        assert!(resolve("other/a/db/", &rules).is_none());
        assert!(resolve("/aws/rds-other/", ENRICHMENT_RULES).is_none());
    }
}
