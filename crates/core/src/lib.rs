//! SampleTrace 의 창 없는 부분: flp 와 zip 을 읽어 어떤 샘플이 언제 어떻게 쓰였는지 알아냅니다.

pub mod analyze;
pub mod audio;
pub mod engine;
pub mod export;
pub mod flp;
pub mod issue;
pub mod package;
pub mod pages;
pub mod paint;
pub mod project;
pub mod render;
pub mod scene;
pub mod start;
pub mod tidy;

#[cfg(any(test, feature = "testkit"))]
pub mod testkit;

pub use issue::Issue;

/// 옆에 다 쓰고 나서 바꿔치기해, 쓰다가 꺼지거나 자리가 모자라도 앞의 파일이 남음
pub fn write_safe(to: &std::path::Path, b: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut name = to.file_name().unwrap_or_default().to_os_string();
    name.push(".tmp");
    let tmp = to.with_file_name(name);
    let run = || {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(b)?;
        f.sync_all()?;
        drop(f);
        swap(&tmp, to)
    };
    run().inspect_err(|_| drop(std::fs::remove_file(&tmp)))
}

/// 있는 파일 위로 옮김. 백신이나 동기화 프로그램이 잠깐 쥐고 있으면 조금 기다렸다 다시
pub fn swap(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    for _ in 0..6 {
        match std::fs::rename(from, to) {
            Err(e) if cfg!(windows) && matches!(e.raw_os_error(), Some(5 | 32)) => std::thread::sleep(std::time::Duration::from_millis(80)),
            r => return r,
        }
    }
    std::fs::rename(from, to)
}

/// 아직 없는 이름: 곡.mp4 → 곡 (2).mp4. 뒤에 붙는 것(ext)은 점까지
pub fn free_name(p: &std::path::Path, ext: &str) -> std::path::PathBuf {
    let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let stem = name.strip_suffix(ext).unwrap_or(&name);
    std::iter::once(p.to_path_buf()).chain((2..10_000).map(|n| p.with_file_name(format!("{stem} ({n}){ext}")))).find(|p| !p.exists()).unwrap_or(p.to_path_buf())
}

/// 이름 끝이 ext 가 아니면 붙임. 저장 창이 붙여 주지 않는 곳에서도 확장자가 빠지지 않게.
/// 붙인 이름은 저장 창이 덮어쓸지 묻지 않은 것이므로 이미 있으면 피함
pub fn with_ext(p: std::path::PathBuf, ends: &str, ext: &str) -> std::path::PathBuf {
    let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    if name.to_lowercase().ends_with(ends) {
        return p;
    }
    free_name(&p.with_file_name(format!("{name}{ext}")), ext)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_that_do_not_cover_other_files() {
        let d = std::env::temp_dir().join(format!("sampletrace-free-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("곡 v1.2.mp4");
        assert_eq!(free_name(&p, ".mp4"), p);
        write_safe(&p, b"1").unwrap();
        write_safe(&p, b"2").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"2");
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
        assert_eq!(free_name(&p, ".mp4"), d.join("곡 v1.2 (2).mp4"));
        assert_eq!(with_ext(d.join("곡 v1.2"), ".mp4", ".mp4"), d.join("곡 v1.2 (2).mp4"));
        assert_eq!(with_ext(d.join("A.JSON"), ".json", ".sampletrace.json"), d.join("A.JSON"));
        assert_eq!(with_ext(d.join("a"), ".json", ".sampletrace.json"), d.join("a.sampletrace.json"));
        let _ = std::fs::remove_dir_all(d);
    }
}
