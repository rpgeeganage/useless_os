//! Bound host measurements by visible Linux cgroup limits, including ancestors.
use std::{
    fs,
    path::{Component, Path},
};

fn number(dir: &Path, name: &str) -> Option<u64> {
    fs::read_to_string(dir.join(name)).ok()?.trim().parse().ok()
}

pub(super) fn clamp(base: &Path, membership: &str, ram: &mut u64, cpus: &mut usize) {
    for line in membership.lines() {
        let mut parts = line.splitn(3, ':');
        let (Some(_), Some(controllers), Some(path)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let controllers: Vec<_> = controllers.split(',').collect();
        let mut roots = Vec::new();
        if controllers == [""] {
            roots.push((base.to_owned(), true));
        }
        if controllers.contains(&"memory") {
            roots.push((base.join("memory"), false));
        }
        if controllers.contains(&"cpu") {
            for name in ["cpu", "cpu,cpuacct", "cpuacct,cpu"] {
                roots.push((base.join(name), false));
            }
        }
        let relative = Path::new(path.trim_start_matches('/'));
        let safe = relative
            .components()
            .all(|p| matches!(p, Component::Normal(_)));
        for (root, unified) in roots {
            let leaf = if safe {
                root.join(relative)
            } else {
                root.clone()
            };
            for dir in leaf.ancestors().take_while(|p| p.starts_with(&root)) {
                let memory = if unified {
                    "memory.max"
                } else {
                    "memory.limit_in_bytes"
                };
                if let Some(bytes) = number(dir, memory) {
                    *ram = (*ram).min(bytes / 1024);
                }
                let quota = if unified {
                    fs::read_to_string(dir.join("cpu.max")).ok().and_then(|s| {
                        let mut values = s.split_whitespace();
                        Some((values.next()?.parse().ok()?, values.next()?.parse().ok()?))
                    })
                } else {
                    number(dir, "cpu.cfs_quota_us").zip(number(dir, "cpu.cfs_period_us"))
                };
                if let Some((q, p)) = quota {
                    if let Some(whole) = q.checked_div(p) {
                        *cpus = (*cpus).min(usize::try_from(whole.max(1)).unwrap_or(usize::MAX));
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parent_and_leaf_and_unlimited() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        fs::create_dir_all(dir.join("service/group")).unwrap();
        fs::write(dir.join("service/memory.max"), "1073741824").unwrap();
        fs::write(dir.join("service/group/memory.max"), "max").unwrap();
        fs::write(dir.join("service/group/cpu.max"), "150000 100000").unwrap();
        let (mut ram, mut cpu) = (16 * 1024 * 1024, 8);
        clamp(dir, "0::/service/group", &mut ram, &mut cpu);
        assert_eq!((ram, cpu), (1024 * 1024, 1));
        fs::create_dir_all(dir.join("cpu")).unwrap();
        fs::write(dir.join("cpu/cpu.cfs_quota_us"), "300000").unwrap();
        fs::write(dir.join("cpu/cpu.cfs_period_us"), "100000").unwrap();
        cpu = 12;
        clamp(dir, "2:cpu,cpuacct:/", &mut ram, &mut cpu);
        assert_eq!(cpu, 3);
    }
}
