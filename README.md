# SampleTrace

*This is made by Claude and I only gave it some ideas.*

*Please consider this if you're vibecoding hater.*

*Some parts may still have weird bugs. Please let me know if you find any.*

Turn a finished song and its FL Studio project into a sample breakdown video.

[한국어](README.ko.md)

![A few seconds of a breakdown video](docs/demo.gif)

Give SampleTrace your finished song and the FL Studio **Zipped loop package** of the same project. It reads the playlist and makes an mp4 that shows, while the song plays, which samples are used, which part of each one you hear, and how it was pitched, stretched, chopped or reversed.

It gives you a draft, not a finished video. Titles are filled in from the file names, and you fix the artists, labels, colors and covers in a table with a live preview. Whatever you enter for a sample is remembered for the next song that uses it.

![The main window](docs/window.png)

<sub>The songs and names in these pictures are made up.</sub>

## Features

- Reads pitch, original BPM, reversal and every cut from the FL Studio playlist
- Finds where the song starts in the playlist, even if you rendered only a part of it
- Turns the page every 4, 8 or 16 bars, starting on the first beat of each section
- Shows vocal chops as a strip of slices under the original waveform
- Shows piano roll patterns in the lower part of the video
- Covers for each sample, and artist names and pictures that change by part for collabs
- Four video sizes: 1080×1350, 1080×1080, 1080×1920 and 1920×1080, all at 30 fps
- Runs offline, and never changes your song, zip or samples
- Interface in English, Japanese and Korean

## Download

Get the zip for your system from **Releases**, on the right side of this page.

- **Windows:** unzip it and run `SampleTrace.exe`. The app is not signed, so if Windows says it protected your PC, press **More info**, then **Run anyway**. Keep `ffmpeg.exe` and `WebView2Loader.dll` next to the exe.
- **Linux:** unzip it and run `./SampleTrace`. You need `webkit2gtk-4.1` and `alsa-lib`. ffmpeg is included.

## How to use

1. In FL Studio, choose **File > Export > Zipped loop package**, and render the song to wav.
2. Drop both files on the window.
3. In the table, check the samples you want to show and set their title, artist, label, color and cover.
4. Look at the yellow markers on the waveform, where the page turns. If one is wrong, move the playhead to the first beat of that section and press `1`. The pages after it follow.
5. Press **Export**. To export only a part, drag on the ruler above the waveform first.

If picture and sound are off, press **Start: FL bar …** under the waveform and enter the bar where the song starts in FL Studio.

| Key | Action |
|---|---|
| Space | Play or pause |
| ← → | Move one beat (one bar with Shift) |
| 1 | Set the first beat at the playhead |
| Ctrl+Z, Ctrl+Y | Undo, redo |
| Ctrl+N | New |
| Ctrl+S, Ctrl+Shift+S | Save, save as |

The [Korean README](README.ko.md) explains every option in detail.

## Limits

- Samples played from the piano roll or step sequencer show as notes, not as waveforms.
- Only the first tempo is used, and pages are divided in 4/4 only. The app shows a notice when a song has tempo automation or another time signature.
- The song has to be one continuous render. If you cut out the middle or changed its speed afterwards, picture and sound drift apart.
- Up to nine rows fit on the screen at once.
- Emoji are left out of the video.
- Checked in detail against a real project saved in FL Studio 24.2.2. Support for the 2025 and 2026 formats has only been tested with made-up files.

## Build from source

You need Rust and Node.js. On Linux you also need the development packages for `webkit2gtk-4.1`, `alsa-lib` and `librsvg`.

```
cd app
npm install
npx tauri build --no-bundle
```

Put `ffmpeg` next to the app or have it in your PATH. The Windows release is cross-compiled from Linux with `--target x86_64-pc-windows-gnu`. Building on Windows itself has not been tested.

Run the tests with:

```
cargo test -p sampletrace-core --features testkit
```

The code comments are in Korean.

## License

SampleTrace's own code is under the [MIT License](LICENSE). ffmpeg, x264, the fonts and the libraries below keep their own licenses.

## Third-party software

- **ffmpeg 6.1.1 and x264** are in the release zips under the GPL, version 2 or later. SampleTrace runs ffmpeg as a separate program. The source code is in `ffmpeg-source.zip` on the release page, and `ffmpeg-build.sh` is the script that built it.
- **Archivo, DM Mono and Noto Sans CJK** (cut down to the parts used here) are under the SIL Open Font License 1.1. The license texts are in `assets/fonts`.
- The licenses of the Rust and JavaScript libraries are in `THIRD_PARTY_NOTICES.txt`.

SampleTrace is not affiliated with Image-Line. FL Studio is a trademark of Image-Line.
