//! 알릴 것과 오류. 화면이 세 언어라서 코드와 값으로 두고, 글은 부르는 쪽에서 고릅니다.
//! `Display` 는 명령줄에서 쓰는 한국어입니다.

use serde::Serialize;
use std::fmt;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Issue {
    pub code: &'static str,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
}

impl Issue {
    pub fn new(code: &'static str) -> Self {
        Issue { code, args: vec![] }
    }
    pub fn with(code: &'static str, args: impl IntoIterator<Item = String>) -> Self {
        Issue { code, args: args.into_iter().collect() }
    }
}

impl fmt::Display for Issue {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let a = |i: usize| self.args.get(i).map(String::as_str).unwrap_or("?");
        match self.code {
            "flp_not_flp" => write!(f, "flp 파일이 아닙니다 (머리가 다름)"),
            "flp_truncated" => write!(f, "flp 가 중간에 끊겼습니다 ({} 바이트 위치)", a(0)),
            "flp_end_mismatch" => write!(f, "flp 를 끝까지 읽었는데 파일 끝과 맞지 않습니다 (읽은 곳 {}, 끝 {})", a(0), a(1)),
            "flp_bad_length" => write!(f, "flp 안의 길이 값이 이상합니다 ({} 바이트 위치)", a(0)),
            "flp_no_tempo" => write!(f, "flp 에서 BPM 을 찾지 못했습니다"),
            "flp_no_playlist" => write!(f, "flp 에 플레이리스트가 없습니다"),
            "flp_playlist_shape" => write!(f, "플레이리스트 항목의 크기를 알 수 없습니다 ({} 바이트)", a(0)),
            "flp_unchecked_version" => write!(f, "확인해 보지 않은 FL Studio 버전입니다 ({}). 값이 맞는지 봐 주십시오", a(0)),
            "flp_item_size" => write!(f, "플레이리스트 항목이 {} 바이트입니다 (이 버전에서 확인한 것은 {})", a(0), a(1)),
            "flp_many_playlists" => write!(f, "플레이리스트 배치 {}개 가운데 {}번째('{}')를 썼습니다", a(0), a(1), a(2)),
            "flp_other_current" => write!(f, "FL Studio 에서 마지막으로 열어 둔 배치는 {}번째인데 가장 긴 {}번째를 썼습니다", a(0), a(1)),
            "zip_open" => write!(f, "zip 을 열지 못했습니다: {}", a(0)),
            "zip_method" => write!(f, "암호가 걸렸거나 읽을 수 없는 방식으로 압축한 zip 입니다"),
            "sample_twins" => write!(f, "이름이 같은 다른 샘플 {}개가 zip 에는 하나뿐이라 같은 파일로 봄: {}", a(1), a(0)),
            "zip_no_flp" => write!(f, "zip 안에 flp 가 없습니다"),
            "zip_many_flp" => write!(f, "zip 안에 flp 가 {}개 있어 '{}'을 썼습니다", a(0), a(1)),
            "sample_missing" => write!(f, "zip 에서 찾지 못한 샘플: {}", a(0)),
            "sample_guess" => write!(f, "이름이 깨져 짐작으로 짝지은 샘플: {} ← {}", a(0), a(1)),
            "sample_length_needed" => write!(f, "파일 길이를 몰라 원본 위치를 정하지 못한 샘플: {}", a(0)),
            "clip_odd" => write!(f, "구간 값이 이상해 뺀 클립 {}개", a(0)),
            "track_off" => write!(f, "꺼진 트랙 위에 놓인 클립 {}개 (빼지 않았음)", a(0)),
            "pattern_items" => write!(f, "샘플을 친 패턴 {}개 (패턴 안의 샘플은 원본 자리를 찾지 않음)", a(0)),
            "pattern_notes" => write!(f, "패턴 {}개의 음을 읽지 못했습니다 (모르는 형식)", a(0)),
            "tempo_moves" => write!(f, "{}쯤부터 템포를 움직이는 오토메이션이 있음. 처음 템포로만 셈하므로 템포가 바뀐 뒤는 어긋날 수 있음", a(0)),
            "meter" => write!(f, "박자표가 {} 인 곳이 있음. 화면은 4/4 로만 나누므로 넘김 지점을 봐 주십시오", a(0)),
            "drift" => write!(f, "{}쯤부터 완성곡과 플레이리스트가 어긋나 보임 (템포가 바뀌거나 중간을 자른 곡일 수 있음)", a(0)),
            "start_found" => write!(f, "곡이 플레이리스트의 {}마디 {}박에서 시작하는 것으로 맞춤", a(0), a(1)),
            "start_unsure" => write!(f, "곡이 플레이리스트의 어디서 시작하는지 확실하지 않음. {}마디 {}박으로 봄", a(0), a(1)),
            "length_mismatch" => write!(f, "플레이리스트는 {}초, 완성곡은 {}초로 다릅니다 (템포 자동화나 렌더 꼬리일 수 있음)", a(0), a(1)),
            "ffmpeg_missing" => write!(f, "ffmpeg 를 찾지 못했습니다"),
            "ffmpeg_blocked" => write!(f, "ffmpeg 를 켜지 못했습니다: {}", a(0)),
            "disk_full" => write!(f, "디스크에 자리가 모자랍니다"),
            "song_changed" => write!(f, "완성곡 파일이 연 뒤에 바뀌었습니다"),
            "song_gone" => write!(f, "완성곡 파일이 그 자리에 없습니다: {}", a(0)),
            "image_lost" => write!(f, "그림을 열 수 없어 빼고 그림: {}", a(0)),
            "letters" => write!(f, "글꼴에 없어 영상에서 빠지는 글자: {}", a(0)),
            "crowded" => write!(f, "줄이 너무 많아 몇 줄이 빠지는 곳: {}", a(0)),
            "audio_decode" => write!(f, "소리를 읽지 못했습니다: {} ({})", a(0), a(1)),
            "project_open" => write!(f, "작업 파일을 열지 못했습니다: {}", a(0)),
            "project_not_ours" => write!(f, "SampleTrace 의 작업 파일이 아닙니다"),
            "project_newer" => write!(f, "더 새로운 SampleTrace 로 저장한 작업 파일입니다"),
            "project_save" => write!(f, "작업 파일을 저장하지 못했습니다: {}", a(0)),
            "image_open" => write!(f, "그림을 열지 못했습니다: {}", a(0)),
            "export_failed" => write!(f, "내보내지 못했습니다: {}", a(0)),
            "frame_failed" => write!(f, "{} 의 화면을 그리지 못했습니다", a(0)),
            "export_cancelled" => write!(f, "내보내기를 멈췄습니다"),
            "io" => write!(f, "파일을 읽지 못했습니다: {}", a(0)),
            c => write!(f, "{c} {:?}", self.args),
        }
    }
}
impl std::error::Error for Issue {}
