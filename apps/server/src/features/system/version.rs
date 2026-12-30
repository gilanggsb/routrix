//! Which build is running. The values are baked in at compile time.

use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Channel {
    Release,
    Local,
}

#[derive(Serialize)]
pub(super) struct BuildInfo {
    pub(super) version: Option<&'static str>,
    commit: Option<&'static str>,
    channel: Channel,
}

/// The build of this binary. `ROUTRIX_VERSION` is set only by the release
/// workflow, `ROUTRIX_GIT_SHA` by the release workflow and `scripts/docker.sh`.
pub(super) fn current_build() -> BuildInfo {
    build_info(
        option_env!("ROUTRIX_VERSION"),
        option_env!("ROUTRIX_GIT_SHA"),
    )
}

/// A release is a build with an `X.Y.Z` version. Empty values count as unset.
fn build_info(version: Option<&'static str>, commit: Option<&'static str>) -> BuildInfo {
    let version = version.filter(|version| is_release_version(version));
    BuildInfo {
        version,
        commit: commit.filter(|commit| !commit.is_empty()),
        channel: match version {
            Some(_) => Channel::Release,
            None => Channel::Local,
        },
    }
}

pub(super) fn is_release_version(version: &str) -> bool {
    let parts: Vec<&str> = version.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::build_info;

    fn info(version: Option<&'static str>, commit: Option<&'static str>) -> serde_json::Value {
        serde_json::to_value(build_info(version, commit)).unwrap()
    }

    #[test]
    fn a_release_version_makes_a_release_build() {
        assert_eq!(
            info(Some("1.24.0"), Some("abc123")),
            json!({ "version": "1.24.0", "commit": "abc123", "channel": "release" })
        );
    }

    #[test]
    fn no_build_args_make_a_local_build() {
        for empty in [None, Some("")] {
            assert_eq!(
                info(empty, empty),
                json!({ "version": null, "commit": null, "channel": "local" })
            );
        }
    }

    #[test]
    fn a_local_build_keeps_its_commit() {
        assert_eq!(
            info(None, Some("abc123-dirty")),
            json!({ "version": null, "commit": "abc123-dirty", "channel": "local" })
        );
    }

    #[test]
    fn anything_but_x_y_z_is_not_a_release() {
        for version in [
            "latest",
            "1.2",
            "1.2.3.4",
            "v1.2.3",
            "1..3",
            "1.2.3-rc1",
            "1.2.x",
        ] {
            assert_eq!(
                info(Some(version), None),
                json!({ "version": null, "commit": null, "channel": "local" }),
                "{version}"
            );
        }
    }
}
