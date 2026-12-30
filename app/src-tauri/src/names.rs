//! 이름 저장소: 한 번 적은 샘플의 제목, 아티스트, 라벨, 색, 커버를 기억합니다.
//! 샘플은 quick_hash 로 알아보므로 파일 이름이 바뀌어도 이어집니다.

use rusqlite::{params, Connection, OptionalExtension};
use sampletrace_core::project::Known;
use std::path::Path;

pub fn open(p: &Path) -> rusqlite::Result<Connection> {
    let c = Connection::open(p)?;
    c.execute_batch(
        "PRAGMA journal_mode=WAL;
         CREATE TABLE IF NOT EXISTS names (
            hash TEXT PRIMARY KEY, file TEXT NOT NULL, title TEXT NOT NULL DEFAULT '', artist TEXT NOT NULL DEFAULT '',
            label TEXT NOT NULL DEFAULT '', color TEXT NOT NULL DEFAULT '', used_at INTEGER NOT NULL);",
    )?;
    // 0.1.1 에서 커버를 더함
    if c.prepare("SELECT cover FROM names LIMIT 0").is_err() {
        c.execute_batch("ALTER TABLE names ADD COLUMN cover TEXT NOT NULL DEFAULT '';")?;
    }
    Ok(c)
}

/// 파일이 망가졌으면 옆으로 치워 두고 새로 시작함
pub fn open_or_renew(p: &Path) -> rusqlite::Result<Connection> {
    let healthy = |c: &Connection| c.query_row("PRAGMA quick_check(1)", [], |r| r.get::<_, String>(0)).is_ok_and(|s| s == "ok");
    let broken = match open(p) {
        Ok(c) if healthy(&c) => return Ok(c),
        Ok(_) => true,
        Err(e) => matches!(e.sqlite_error_code(), Some(rusqlite::ErrorCode::NotADatabase | rusqlite::ErrorCode::DatabaseCorrupt)),
    };
    if broken {
        let _ = std::fs::rename(p, p.with_extension("broken.db"));
        for tail in ["db-wal", "db-shm"] {
            let _ = std::fs::remove_file(p.with_extension(tail));
        }
    }
    open(p)
}

pub fn get(c: &Connection, hash: &str) -> rusqlite::Result<Option<Known>> {
    c.query_row("SELECT title, artist, label, color, cover FROM names WHERE hash = ?1", [hash], |r| {
        let cover: String = r.get(4)?;
        let cover = (!cover.is_empty()).then(|| cover.into());
        Ok(Known { title: r.get(0)?, artist: r.get(1)?, label: r.get(2)?, color: r.get(3)?, cover })
    })
    .optional()
}

/// 빈 값은 지운 것이므로 그대로 비움. 모두 비면 기억하지 않음
pub fn put(c: &Connection, hash: &str, file: &str, k: &Known) -> rusqlite::Result<()> {
    if *k == Known::default() {
        c.execute("DELETE FROM names WHERE hash = ?1", [hash])?;
        return Ok(());
    }
    c.execute(
        "INSERT INTO names (hash, file, title, artist, label, color, cover, used_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, unixepoch())
         ON CONFLICT (hash) DO UPDATE SET file = ?2, title = ?3, artist = ?4, label = ?5, color = ?6, cover = ?7, used_at = unixepoch()",
        params![hash, file, k.title, k.artist, k.label, k.color, k.cover.as_deref().unwrap_or(Path::new("")).to_string_lossy()],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_by_hash() {
        let c = open(Path::new(":memory:")).unwrap();
        let k = Known { title: "제목".into(), artist: "아티스트".into(), ..Default::default() };
        put(&c, "h", "a.wav", &k).unwrap();
        put(&c, "h", "b.wav", &Known { label: "VOCALS".into(), ..k.clone() }).unwrap();
        assert_eq!(get(&c, "h").unwrap().unwrap().label, "VOCALS");
        assert_eq!(get(&c, "x").unwrap(), None);
        put(&c, "h", "b.wav", &Known::default()).unwrap();
        assert_eq!(get(&c, "h").unwrap(), None);
    }

    #[test]
    fn a_broken_store_is_set_aside() {
        let p = std::env::temp_dir().join(format!("sampletrace-broken-{}.db", std::process::id()));
        std::fs::write(&p, "이것은 저장소가 아님".repeat(200)).unwrap();
        let c = open_or_renew(&p).unwrap();
        put(&c, "h", "a.wav", &Known { title: "제목".into(), ..Default::default() }).unwrap();
        drop(c);
        assert_eq!(get(&open_or_renew(&p).unwrap(), "h").unwrap().unwrap().title, "제목");
        assert!(p.with_extension("broken.db").is_file());
        for f in ["db", "broken.db"] {
            let _ = std::fs::remove_file(p.with_extension(f));
        }
    }

    #[test]
    fn opens_a_store_from_before_covers() {
        let p = std::env::temp_dir().join(format!("sampletrace-names-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        Connection::open(&p)
            .unwrap()
            .execute_batch(
                "CREATE TABLE names (hash TEXT PRIMARY KEY, file TEXT NOT NULL, title TEXT NOT NULL DEFAULT '', artist TEXT NOT NULL DEFAULT '',
                    label TEXT NOT NULL DEFAULT '', color TEXT NOT NULL DEFAULT '', used_at INTEGER NOT NULL);
                 INSERT INTO names VALUES ('h', 'a.wav', '제목', '', '', '', 1);",
            )
            .unwrap();
        let c = open(&p).unwrap();
        let mut k = get(&c, "h").unwrap().unwrap();
        assert_eq!((k.title.as_str(), &k.cover), ("제목", &None));
        k.cover = Some("/x/표지.png".into());
        put(&c, "h", "a.wav", &k).unwrap();
        drop(c);
        assert_eq!(get(&open(&p).unwrap(), "h").unwrap(), Some(k));
        let _ = std::fs::remove_file(&p);
    }
}
