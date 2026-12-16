/* Minimal PipeWire ScreenCast stream receiver compiled directly against system PipeWire headers
 * to avoid libspa-rs version skew across distro PipeWire releases (e.g. 0.3.48 on Ubuntu 22.04 vs 1.0+). */
#include <pipewire/pipewire.h>
#include <spa/param/video/format-utils.h>
#include <spa/debug/types.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

typedef void (*hawk_pw_frame_cb)(
    const uint8_t *data,
    uint32_t size,
    uint32_t width,
    uint32_t height,
    uint32_t stride,
    int is_rgb_order,
    void *userdata
);

typedef struct {
    struct pw_thread_loop *loop;
    struct pw_context *context;
    struct pw_core *core;
    struct pw_stream *stream;
    struct spa_hook listener;
    struct spa_video_info_raw video;
    int has_format;
    hawk_pw_frame_cb on_frame;
    void *userdata;
} HawkPwSession;

static void on_param_changed(void *userdata, uint32_t id, const struct spa_pod *param) {
    HawkPwSession *s = (HawkPwSession *)userdata;
    if (!param || id != SPA_PARAM_Format) return;
    if (spa_format_video_raw_parse(param, &s->video) >= 0) {
        s->has_format = 1;
    }
}

static void on_process(void *userdata) {
    HawkPwSession *s = (HawkPwSession *)userdata;
    struct pw_buffer *b = pw_stream_dequeue_buffer(s->stream);
    if (!b) return;

    struct spa_buffer *buf = b->buffer;
    if (s->has_format && buf && buf->n_datas > 0 && buf->datas[0].data != NULL && buf->datas[0].chunk != NULL) {
        uint32_t size = buf->datas[0].chunk->size;
        uint32_t offset = buf->datas[0].chunk->offset;
        uint32_t maxsize = buf->datas[0].maxsize;
        uint32_t w = s->video.size.width;
        uint32_t h = s->video.size.height;
        uint32_t stride = (uint32_t)buf->datas[0].chunk->stride;
        if (stride == 0 && w > 0) stride = w * 4;
        if (size > 0 && offset < maxsize && offset + size <= maxsize && w > 0 && h > 0 && s->on_frame) {
            const uint8_t *ptr = (const uint8_t *)buf->datas[0].data + offset;
            int is_rgb = (s->video.format == SPA_VIDEO_FORMAT_RGBx || s->video.format == SPA_VIDEO_FORMAT_RGBA) ? 1 : 0;
            s->on_frame(ptr, size, w, h, stride, is_rgb, s->userdata);
        }
    }

    pw_stream_queue_buffer(s->stream, b);
}

static const struct pw_stream_events STREAM_EVENTS = {
    .version = PW_VERSION_STREAM_EVENTS,
    .param_changed = on_param_changed,
    .process = on_process,
};

void *hawk_pw_start(int pw_fd, uint32_t node_id, hawk_pw_frame_cb cb, void *userdata) {
    pw_init(NULL, NULL);

    HawkPwSession *s = (HawkPwSession *)calloc(1, sizeof(HawkPwSession));
    if (!s) {
        close(pw_fd);
        return NULL;
    }
    s->on_frame = cb;
    s->userdata = userdata;

    s->loop = pw_thread_loop_new("hawk-screencast", NULL);
    if (!s->loop) {
        close(pw_fd);
        free(s);
        return NULL;
    }

    pw_thread_loop_lock(s->loop);
    s->context = pw_context_new(pw_thread_loop_get_loop(s->loop), NULL, 0);
    if (!s->context) goto fail;

    s->core = pw_context_connect_fd(s->context, pw_fd, NULL, 0);
    if (!s->core) goto fail;

    struct pw_properties *props = pw_properties_new(
        PW_KEY_MEDIA_TYPE, "Video",
        PW_KEY_MEDIA_CATEGORY, "Capture",
        PW_KEY_MEDIA_ROLE, "Screen",
        NULL
    );
    s->stream = pw_stream_new(s->core, "hawk-screencast", props);
    if (!s->stream) goto fail;

    pw_stream_add_listener(s->stream, &s->listener, &STREAM_EVENTS, s);

    uint8_t buffer[1024];
    struct spa_pod_builder b = SPA_POD_BUILDER_INIT(buffer, sizeof(buffer));
    struct spa_rectangle def_rect = SPA_RECTANGLE(1920, 1080);
    struct spa_rectangle min_rect = SPA_RECTANGLE(1, 1);
    struct spa_rectangle max_rect = SPA_RECTANGLE(8192, 8192);
    struct spa_fraction def_fps = SPA_FRACTION(30, 1);
    struct spa_fraction min_fps = SPA_FRACTION(0, 1);
    struct spa_fraction max_fps = SPA_FRACTION(60, 1);

    const struct spa_pod *params[1];
    params[0] = (const struct spa_pod *)spa_pod_builder_add_object(
        &b,
        SPA_TYPE_OBJECT_Format, SPA_PARAM_EnumFormat,
        SPA_FORMAT_mediaType, SPA_POD_Id(SPA_MEDIA_TYPE_video),
        SPA_FORMAT_mediaSubtype, SPA_POD_Id(SPA_MEDIA_SUBTYPE_raw),
        SPA_FORMAT_VIDEO_format, SPA_POD_CHOICE_ENUM_Id(
            5,
            SPA_VIDEO_FORMAT_BGRx,
            SPA_VIDEO_FORMAT_BGRx,
            SPA_VIDEO_FORMAT_BGRA,
            SPA_VIDEO_FORMAT_RGBx,
            SPA_VIDEO_FORMAT_RGBA
        ),
        SPA_FORMAT_VIDEO_size, SPA_POD_CHOICE_RANGE_Rectangle(&def_rect, &min_rect, &max_rect),
        SPA_FORMAT_VIDEO_framerate, SPA_POD_CHOICE_RANGE_Fraction(&def_fps, &min_fps, &max_fps)
    );

    if (pw_stream_connect(
            s->stream,
            PW_DIRECTION_INPUT,
            node_id,
            (enum pw_stream_flags)(PW_STREAM_FLAG_AUTOCONNECT | PW_STREAM_FLAG_MAP_BUFFERS),
            params,
            1) < 0) {
        goto fail;
    }

    if (pw_thread_loop_start(s->loop) < 0) {
        goto fail;
    }
    pw_thread_loop_unlock(s->loop);
    return s;

fail:
    if (s->stream) pw_stream_destroy(s->stream);
    if (s->core) pw_core_disconnect(s->core);
    if (s->context) pw_context_destroy(s->context);
    pw_thread_loop_unlock(s->loop);
    pw_thread_loop_destroy(s->loop);
    free(s);
    return NULL;
}

void hawk_pw_stop(void *handle) {
    if (!handle) return;
    HawkPwSession *s = (HawkPwSession *)handle;
    pw_thread_loop_stop(s->loop);
    if (s->stream) pw_stream_destroy(s->stream);
    if (s->core) pw_core_disconnect(s->core);
    if (s->context) pw_context_destroy(s->context);
    pw_thread_loop_destroy(s->loop);
    free(s);
}
