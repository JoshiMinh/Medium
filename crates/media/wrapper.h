// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only

#include <libavcodec/avcodec.h>
#include <libavformat/avformat.h>
#include <libavutil/hwcontext.h>
#include <libavutil/mastering_display_metadata.h>
#include <libavutil/pixdesc.h>
#include <libavutil/opt.h>
#include <libswresample/swresample.h>
#include <libswscale/swscale.h>
#ifdef _WIN32
#include <libavutil/hwcontext_d3d12va.h>
#endif

// These are macros, which bindgen can't read.
enum {
    MEDIUM_AGAIN = AVERROR(EAGAIN),
    MEDIUM_END = AVERROR_EOF,
    MEDIUM_INVALID_DATA = AVERROR_INVALIDDATA,
    MEDIUM_NO_MEMORY = AVERROR(ENOMEM),
    MEDIUM_NO_DECODER = AVERROR_DECODER_NOT_FOUND,
};
static const int64_t MEDIUM_NO_TIME = AV_NOPTS_VALUE;
