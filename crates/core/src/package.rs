//! zipped loop package 열기: 안의 flp 를 읽고, 채널에 적힌 샘플과 zip 안의 파일을 짝짓습니다.
//! 원본 zip 에는 아무것도 쓰지 않습니다.

use crate::flp::{self, Flp};
use crate::Issue;
use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{self, BufReader, Read};
use std::path::{Path, PathBuf};
use unicode_normalization::UnicodeNormalization;

pub type Zip = zip::ZipArchive<BufReader<File>>;

pub struct Package {
    pub flp: Flp,
    pub flp_name: String,
    pub issues: Vec<Issue>,
    /// 샘플 경로(flp 에 적힌 것) → zip 안의 파일
    pub members: HashMap<String, Member>,
    zip: Option<Zip>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Member {
    pub index: usize,
    pub name: String,
    pub size: u64,
    /// 이름이 깨져 짐작으로 짝지음
    pub guessed: bool,
}

struct Entry {
    index: usize,
    size: u64,
    /// 풀 수 있는 이름들. 앞이 먼저
    names: Vec<String>,
    raw: Vec<u8>,
}

fn base(s: &str) -> &str {
    s.rsplit(['/', '\\']).next().unwrap_or(s)
}

fn key(s: &str) -> String {
    base(s).nfc().collect::<String>().to_lowercase()
}

/// zip 안의 이름을 utf-8, cp949, cp932 로 풀어 봅니다. cp932 의 0x5C(\) 는 글자 뒤쪽 바이트일 수 있어
/// 다 풀고 나서 폴더를 뗍니다.
fn decode_names(raw: &[u8]) -> Vec<String> {
    let mut out = vec![];
    let mut add = |s: String| {
        if !out.contains(&s) {
            out.push(s)
        }
    };
    if let Ok(s) = std::str::from_utf8(raw) {
        add(s.to_string());
    }
    for enc in [encoding_rs::EUC_KR, encoding_rs::SHIFT_JIS] {
        if let Some(s) = enc.decode_without_bom_handling_and_without_replacement(raw) {
            add(s.into_owned());
        }
    }
    if out.is_empty() {
        out.push(String::from_utf8_lossy(raw).into_owned());
    }
    out
}

/// 파일 이름 앞의 폴더가 뒤에서부터 몇 겹이나 같은지
fn alike(path: &str, names: &[String]) -> usize {
    let up = |s: &str| -> Vec<String> { s.nfc().collect::<String>().to_lowercase().rsplit(['/', '\\']).skip(1).map(String::from).collect() };
    let want = up(path);
    names.iter().map(|n| up(n).iter().zip(&want).take_while(|(a, b)| a == b).count()).max().unwrap_or(0)
}

/// '?' 나 '_' 로 바뀐 글자를 아무 글자로 보고 견줌
fn wildcard(broken: &str, want: &str) -> bool {
    let (b, w): (Vec<char>, Vec<char>) = (key(broken).chars().collect(), key(want).chars().collect());
    b.len() == w.len() && b.iter().zip(&w).all(|(x, y)| x == y || (!y.is_ascii() && matches!(x, '?' | '_' | '\u{fffd}')))
}

impl Package {
    /// zip 이나 flp 하나를 엽니다
    pub fn open(path: &Path) -> Result<Package, Issue> {
        let err = |e: &dyn std::fmt::Display| Issue::with("io", [format!("{}: {e}", path.display())]);
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("flp")) {
            let b = std::fs::read(path).map_err(|e| err(&e))?;
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            return Ok(Package { flp: flp::parse(&b)?, flp_name: name, issues: vec![], members: HashMap::new(), zip: None });
        }
        let f = File::open(path).map_err(|e| err(&e))?;
        let mut zip = Zip::new(BufReader::new(f)).map_err(|e| Issue::with("zip_open", [e.to_string()]))?;
        let mut entries = vec![];
        for i in 0..zip.len() {
            let e = zip.by_index_raw(i).map_err(|e| Issue::with("zip_open", [e.to_string()]))?;
            // 맥에서 다시 묶은 zip 에 딸려 오는 찌꺼기
            if e.is_dir() || e.name_raw().starts_with(b"__MACOSX/") {
                continue;
            }
            entries.push(Entry { index: i, size: e.size(), names: decode_names(e.name_raw()), raw: e.name_raw().to_vec() });
        }

        let mut flps: Vec<&Entry> = entries.iter().filter(|e| e.raw.to_ascii_lowercase().ends_with(b".flp")).collect();
        flps.sort_by_key(|e| std::cmp::Reverse(e.size));
        let main = *flps.first().ok_or(Issue::new("zip_no_flp"))?;
        let flp_name = base(&main.names[0]).to_string();
        let mut issues = vec![];
        if flps.len() > 1 {
            issues.push(Issue::with("zip_many_flp", [flps.len().to_string(), flp_name.clone()]));
        }
        let mut b = Vec::with_capacity(main.size as usize);
        zip.by_index(main.index)
            .map_err(|e| match e {
                // 암호를 걸었거나 드문 방식으로 압축함
                zip::result::ZipError::UnsupportedArchive(_) => Issue::new("zip_method"),
                e => Issue::with("zip_open", [e.to_string()]),
            })?
            .read_to_end(&mut b)
            .map_err(|e| Issue::with("zip_open", [e.to_string()]))?;
        let flp = flp::parse(&b)?;

        let members = match_members(&flp, &entries, &mut issues);
        Ok(Package { flp, flp_name, issues, members, zip: Some(zip) })
    }

    pub fn has_files(&self) -> bool {
        self.zip.is_some()
    }

    /// 샘플 하나를 폴더에 풉니다. 이름은 번호로 바꿔 긴 이름이나 위험한 이름을 피합니다
    pub fn extract(&mut self, path_in_flp: &str, dir: &Path) -> Result<PathBuf, Issue> {
        let m = self.members.get(path_in_flp).ok_or_else(|| Issue::with("sample_missing", [base(path_in_flp).to_string()]))?.clone();
        let ext: String = Path::new(base(path_in_flp))
            .extension()
            .map(|e| e.to_string_lossy().chars().filter(char::is_ascii_alphanumeric).take(5).collect())
            .unwrap_or_default();
        let out = dir.join(format!("{}.{ext}", m.index));
        if out.metadata().is_ok_and(|x| x.len() == m.size) {
            return Ok(out);
        }
        let run = || -> io::Result<()> {
            let zip = self.zip.as_mut().unwrap();
            let mut r = zip.by_index(m.index).map_err(io::Error::other)?;
            io::copy(&mut r, &mut File::create(&out)?)?;
            Ok(())
        };
        let mut run = run;
        run().map_err(|e| Issue::with("io", [format!("{}: {e}", m.name)]))?;
        Ok(out)
    }
}

fn match_members(flp: &Flp, entries: &[Entry], issues: &mut Vec<Issue>) -> HashMap<String, Member> {
    let mut by_name: HashMap<String, Vec<(usize, &Entry, String)>> = HashMap::new();
    for e in entries {
        for (rank, n) in e.names.iter().enumerate() {
            by_name.entry(key(n)).or_default().push((rank, e, base(n).to_string()));
        }
    }
    let wants: BTreeMap<&str, &str> =
        flp.channels.iter().filter_map(|c| Some((c.path.as_deref()?, c.file_name()?))).collect();
    let mut out = HashMap::new();
    let mut taken = vec![];
    let mut left = vec![];
    // 폴더만 다르고 이름이 같은 샘플들. 폴더가 가장 많이 겹치는 것과 짝짓고, 짝이 모자라면 알림
    let mut twins: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (path, name) in &wants {
        match by_name.get(&key(name)).and_then(|v| v.iter().min_by_key(|x| (std::cmp::Reverse(alike(path, &x.1.names)), taken.contains(&x.1.index), x.0))) {
            Some((_, e, n)) => {
                twins.entry(key(name)).or_default().push(e.index);
                taken.push(e.index);
                out.insert(path.to_string(), Member { index: e.index, name: n.clone(), size: e.size, guessed: false });
            }
            None => left.push((*path, *name)),
        }
    }
    for (name, mut v) in twins {
        let n = v.len();
        v.sort();
        v.dedup();
        if v.len() < n {
            let name = wants.values().find(|w| key(w) == name).map_or(name.clone(), |w| w.to_string());
            issues.push(Issue::with("sample_twins", [name, n.to_string()]));
        }
    }
    for (path, name) in left {
        let hits: Vec<&Entry> =
            entries.iter().filter(|e| !taken.contains(&e.index) && e.names.iter().any(|n| wildcard(n, name))).collect();
        // 하나로 좁혀지고, 그 이름을 노리는 다른 샘플도 없을 때만
        let rivals = |e: &Entry| wants.values().filter(|w| e.names.iter().any(|n| wildcard(n, w))).count();
        match hits[..] {
            [e] if rivals(e) == 1 => {
                let n = base(&e.names[0]).to_string();
                issues.push(Issue::with("sample_guess", [name.to_string(), n.clone()]));
                out.insert(path.to_string(), Member { index: e.index, name: n, size: e.size, guessed: true });
            }
            _ => issues.push(Issue::with("sample_missing", [name.to_string()])),
        }
    }
    out
}

/// 앞 64 KiB 와 크기로 만드는 지문. SampleManager 의 quick_hash 와 값이 같습니다
pub fn quick_hash(path: &Path) -> io::Result<String> {
    let f = File::open(path)?;
    let size = f.metadata()?.len();
    let mut buf = vec![];
    f.take(64 * 1024).read_to_end(&mut buf)?;
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in buf.iter().chain(size.to_le_bytes().iter()) {
        h = (h ^ *b as u64).wrapping_mul(0x0000_0100_0000_01b3);
    }
    Ok(format!("{h:016x}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::*;

    fn pack(tag: &str, paths: &[&str], files: &[(&[u8], &[u8])]) -> (Package, PathBuf) {
        let mut b = FlpBuilder::new("26.2.3.1", 200.0);
        for (i, p) in paths.iter().enumerate() {
            b.channel(Ch::new(i as u16, p));
        }
        b.arrangement("", &[It::clip(0, 0, 96, 0.0, 300.0)]);
        let flp = b.build();
        let mut all: Vec<(&[u8], &[u8])> = vec![(b"song.flp", &flp)];
        all.extend_from_slice(files);
        let dir = std::env::temp_dir().join(format!("sampletrace-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("song.zip");
        std::fs::write(&p, zip_raw(&all)).unwrap();
        (Package::open(&p).unwrap(), dir)
    }

    #[test]
    fn names_in_three_encodings() {
        let ko = encoding_rs::EUC_KR.encode("보컬 조각.wav").0.into_owned();
        // 表 는 cp932 에서 둘째 바이트가 \ 입니다
        let ja = encoding_rs::SHIFT_JIS.encode("表ソ能 まちカド.wav").0.into_owned();
        let (mut p, d) = pack(
            "enc",
            &["C:\\a\\보컬 조각.wav", "D:\\b\\表ソ能 まちカド.wav", "%FLStudioUserData%\\ひろ.mp3", "C:\\Kick.WAV", "C:\\없음.wav"],
            &[(&ko, b"ko"), (&ja, b"ja"), ("Samples/ひろ.mp3".as_bytes(), b"utf"), (b"kick.wav", b"k")],
        );
        let read = |p: &mut Package, n: &str| std::fs::read(p.extract(n, &d).unwrap()).unwrap();
        assert_eq!(read(&mut p, "C:\\a\\보컬 조각.wav"), b"ko");
        assert_eq!(read(&mut p, "D:\\b\\表ソ能 まちカド.wav"), b"ja");
        assert_eq!(read(&mut p, "%FLStudioUserData%\\ひろ.mp3"), b"utf");
        assert_eq!(read(&mut p, "C:\\Kick.WAV"), b"k");
        assert_eq!(p.issues, [Issue::with("sample_missing", ["없음.wav".into()])]);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn broken_names_only_when_certain() {
        let (p, d) = pack(
            "broken",
            &["C:\\ひろ12.wav", "C:\\가나.wav", "C:\\다라.wav"],
            &[(b"??12.wav", b"1"), (b"__.wav", b"2")],
        );
        assert!(p.members["C:\\ひろ12.wav"].guessed);
        assert_eq!(p.members.len(), 1); // 가나/다라 는 어느 쪽인지 모름
        assert_eq!(p.issues.iter().filter(|i| i.code == "sample_missing").count(), 2);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn same_name_in_different_folders() {
        let paths = ["C:\\가\\hit.wav", "C:\\나\\hit.wav"];
        let (mut p, d) = pack("twin", &paths, &[("나/hit.wav".as_bytes(), b"2"), ("가/hit.wav".as_bytes(), b"1"), (b"__MACOSX/._song.flp", b"x")]);
        assert_eq!(paths.map(|n| std::fs::read(p.extract(n, &d).unwrap()).unwrap()), [b"1", b"2"]);
        assert!(p.issues.is_empty());
        let _ = std::fs::remove_dir_all(d);
        // zip 에 하나만 들어 있으면 함께 쓰고 알림
        let (p, d) = pack("twin1", &paths, &[(b"hit.wav", b"1")]);
        assert_eq!(p.members.len(), 2);
        assert_eq!(p.issues, [Issue::with("sample_twins", ["hit.wav".into(), "2".into()])]);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn hash_same_as_samplemanager() {
        let p = std::env::temp_dir().join(format!("sampletrace-h-{}", std::process::id()));
        std::fs::write(&p, b"abc").unwrap();
        // FNV-1a("abc" + 3u64)
        let mut h: u64 = 0xcbf29ce484222325;
        for b in [97u8, 98, 99, 3, 0, 0, 0, 0, 0, 0, 0] {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        assert_eq!(quick_hash(&p).unwrap(), format!("{h:016x}"));
        let _ = std::fs::remove_file(p);
    }
}
