#!/bin/bash
# ffmpeg 를 필요한 것만 넣어 빌드: ffmpeg-build.sh linux|win
# Minimal static ffmpeg. Run it in the folder that holds the x264, ffmpeg and zlib .orig tarballs.
set -e
T=$1; R=$PWD/$T; mkdir -p $R/src && cd $R/src
tar xf ../../x264_*.orig.tar.?z ; tar xf ../../ffmpeg_*.orig.tar.?z; tar xf ../../zlib_*.orig.tar.?z
X=$(ls -d x264*/ | head -1); F=$(ls -d ffmpeg*/ | head -1); Z=$(ls -d zlib*/ | head -1); P=$R/out
if [ $T = win ]; then
  X1="--host=x86_64-w64-mingw32 --cross-prefix=x86_64-w64-mingw32-"; F1="--arch=x86_64 --target-os=mingw32 --cross-prefix=x86_64-w64-mingw32- --enable-cross-compile --extra-ldflags=-static"
  (cd $Z && x86_64-w64-mingw32-gcc -O2 -c adler32.c crc32.c deflate.c infback.c inffast.c inflate.c inftrees.c trees.c zutil.c compress.c uncompr.c gz*.c && x86_64-w64-mingw32-ar rcs libz.a *.o && mkdir -p $P/lib $P/include && cp libz.a $P/lib && cp zlib.h zconf.h $P/include)
else
  X1=""; F1="--extra-ldflags=-static --extra-libs=-lm\ -lpthread"
  (cd $Z && ./configure --static --prefix=$P >/dev/null && make -s -j2 install >/dev/null)
fi
(cd $X && ./configure $X1 --prefix=$P --enable-static --disable-cli --disable-opencl --disable-interlaced --enable-pic >/dev/null && make -s -j2 >/dev/null && make -s install)
cd $F
eval PKG_CONFIG_LIBDIR=$P/lib/pkgconfig ./configure $F1 --pkg-config=pkg-config --pkg-config-flags=--static --prefix=$P --extra-cflags=-I$P/include --extra-ldflags=-L$P/lib \
 --enable-gpl --enable-static --disable-shared --disable-everything --disable-autodetect --disable-doc --disable-debug --disable-ffplay --disable-ffprobe --disable-network --enable-zlib --enable-libx264 \
 --enable-protocol=file,pipe --enable-swresample --enable-swscale \
 --enable-demuxer=rawvideo,wav,w64,mp3,ogg,flac,wv,aiff,mov,aac,ape,caf,matroska,image2 --enable-muxer=mov,mp4,wav,pcm_f32le,pcm_s16le,null \
 --enable-decoder=rawvideo,pcm_*,adpcm_ms,adpcm_ima_wav,mp3,mp3float,vorbis,flac,wavpack,opus,aac,alac,ape,h264 --enable-encoder=libx264,aac,pcm_f32le,pcm_s16le \
 --enable-parser=mpegaudio,flac,vorbis,opus,aac,h264 --enable-bsf=aac_adtstoasc,h264_mp4toannexb,extract_extradata,vp9_superframe \
 --enable-filter=aresample,aformat,anull,atrim,format,null,scale,trim,pan,areverse,crop > $R/conf.log 2>&1 || { tail -5 $R/conf.log; tail -20 ffbuild/config.log; exit 1; }
make -s -j2 >$R/make.log 2>&1 || { tail -20 $R/make.log; exit 1; }
S=strip; [ $T = win ] && S=x86_64-w64-mingw32-strip; E=ffmpeg; [ $T = win ] && E=ffmpeg.exe
$S $E; cp $E COPYING.GPLv2 $R/; ls -la $R/$E
