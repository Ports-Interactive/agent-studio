//! A recorded cwd is untrusted. Even a directory existence check against
//! an arbitrary network share can start a connection. Only local directories
//! and WSL distributions managed by this computer may be probed.

use super::*;

fn managed(fleet: &Value, local: &str, name: &str, path: &str) -> bool {
    !name.is_empty()
        && !name.ends_with([' ', '.'])
        && !name.chars().any(|ch| {
            ch.is_control() || ['/', '\\', ':', '<', '>', '|', '?', '*', '"'].contains(&ch)
        })
        && !path.split('/').any(|part| {
            part == ".." || part == "." || part.contains(':') || part.chars().any(char::is_control)
        })
        && fleet["environments"]
            .as_array()
            .is_some_and(|environments| {
                environments.iter().any(|row| {
                    row["platform"] == "wsl"
                        && row["discoveredOn"] == local
                        && row["distribution"]
                            .as_str()
                            .is_some_and(|d| crate::wsl::same_distribution(d, name))
                })
            })
}

pub(crate) fn place_allowed(fleet: &Value, local: &str, cwd: &str) -> bool {
    if let Some((name, linux)) = imports::wsl_share(cwd) {
        return managed(fleet, local, &name, &linux);
    }
    if cwd.starts_with(r"\\") || cwd.starts_with("//") {
        return cfg!(windows) && paths::local(Path::new(cwd));
    }
    !cfg!(windows) || cwd.as_bytes().get(1) != Some(&b':') || paths::local(Path::new(cwd))
}

fn probe(fleet: &Value, local: &str, path: &Path, check_wsl: impl FnOnce(&Path) -> bool) -> bool {
    let Some(cwd) = path.to_str() else {
        return false;
    };
    if let Some((name, linux)) = imports::wsl_share(cwd) {
        return managed(fleet, local, &name, &linux) && check_wsl(path);
    }
    place_allowed(fleet, local, cwd) && directory(path)
}

pub(crate) fn project_folder(fleet: &Value, local: &str, path: &Path) -> bool {
    probe(fleet, local, path, |path| cfg!(windows) && path.is_dir())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_foreign_share_or_distribution_cannot_start_an_implicit_directory_probe() {
        let fleet = json!({"environments":[
            {"platform":"wsl","discoveredOn":"here","distribution":"Ubuntu"},
            {"platform":"wsl","discoveredOn":"there","distribution":"Debian"}
        ]});
        for path in [
            r"\\elsewhere.invalid\location",
            "//elsewhere.invalid/location",
            r"\\?\UNC\elsewhere.invalid\share",
            r"\\wsl.localhost\Debian\project",
            r"\\wsl$\Ubuntu\..\project",
            r"\\wsl$\Other\project",
            r"\\wsl.localhost\..\project",
        ] {
            assert!(!place_allowed(&fleet, "here", path));
            assert!(!probe(&fleet, "here", Path::new(path), |_| panic!(
                "unexpected WSL read"
            )));
        }
        for path in [r"\\wsl.localhost\Ubuntu\home\example", r"\\wsl$\ubuntu\opt"] {
            assert!(place_allowed(&fleet, "here", path));
            assert!(probe(&fleet, "here", Path::new(path), |offered| offered
                == Path::new(path)));
        }
        let local = tempfile::tempdir().unwrap();
        assert!(project_folder(&fleet, "here", local.path()));
        assert!(!project_folder(
            &fleet,
            "here",
            &local.path().join("unavailable")
        ));
    }
}
