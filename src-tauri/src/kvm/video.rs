//! H.264 Media Foundation hardware/software encoder (`#[cfg(windows)]`) and shared codec/resolution helpers.

#[cfg(windows)]
mod win_video {
use std::ffi::c_void;
use std::mem::ManuallyDrop;
use windows::core::{Interface, VARIANT};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Device, ID3D11DeviceContext, ID3D11Multithread, ID3D11Resource, ID3D11Texture2D,
    ID3D11VideoContext, ID3D11VideoDevice, ID3D11VideoProcessor, ID3D11VideoProcessorEnumerator,
    ID3D11VideoProcessorInputView, ID3D11VideoProcessorOutputView, D3D11_BIND_RENDER_TARGET,
    D3D11_BIND_SHADER_RESOURCE, D3D11_CPU_ACCESS_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ,
    D3D11_TEX2D_VPIV, D3D11_TEX2D_VPOV, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
    D3D11_USAGE_STAGING, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE, D3D11_VIDEO_PROCESSOR_CONTENT_DESC,
    D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC, D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0,
    D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC, D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0,
    D3D11_VIDEO_PROCESSOR_STREAM, D3D11_VIDEO_USAGE_OPTIMAL_SPEED, D3D11_VPIV_DIMENSION_TEXTURE2D,
    D3D11_VPOV_DIMENSION_TEXTURE2D,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_NV12, DXGI_RATIONAL, DXGI_SAMPLE_DESC,
};
use windows::Win32::Media::MediaFoundation::{
    eAVEncCommonRateControlMode_CBR, eAVEncCommonRateControlMode_LowDelayVBR,
    eAVEncH264VProfile_Base, eAVEncH264VProfile_Main, ICodecAPI, IMFActivate, IMFDXGIDeviceManager,
    IMFMediaBuffer, IMFMediaEventGenerator, IMFSample, IMFTransform,
    CODECAPI_AVEncCommonMeanBitRate, CODECAPI_AVEncCommonRateControlMode,
    CODECAPI_AVEncMPVDefaultBPictureCount, CODECAPI_AVEncMPVGOPSize,
    CODECAPI_AVEncVideoForceKeyFrame, CODECAPI_AVLowLatencyMode, MFCreateDXGIDeviceManager,
    MFCreateDXGISurfaceBuffer, MFCreateMediaType, MFCreateMemoryBuffer, MFCreateSample, MFShutdown,
    MFStartup, MFTEnumEx, MFVideoFormat_H264, MFVideoFormat_NV12, MFVideoInterlace_Progressive,
    MFT_CATEGORY_VIDEO_ENCODER, MFT_ENUM_FLAG_ASYNCMFT, MFT_ENUM_FLAG_HARDWARE,
    MFT_ENUM_FLAG_SORTANDFILTER, MFT_ENUM_FLAG_SYNCMFT,
    MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, MFT_MESSAGE_NOTIFY_END_OF_STREAM,
    MFT_MESSAGE_NOTIFY_START_OF_STREAM, MFT_MESSAGE_SET_D3D_MANAGER, MFT_OUTPUT_DATA_BUFFER,
    MFT_OUTPUT_STREAM_PROVIDES_SAMPLES, MFT_REGISTER_TYPE_INFO, METransformHaveOutput,
    METransformNeedInput, MFMediaType_Video, MFSTARTUP_NOSOCKET, MF_EVENT_FLAG_NO_WAIT,
    MF_E_NO_EVENTS_AVAILABLE, MF_E_TRANSFORM_NEED_MORE_INPUT, MF_E_TRANSFORM_STREAM_CHANGE,
    MF_MT_AVG_BITRATE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE,
    MF_MT_MAJOR_TYPE, MF_MT_MPEG2_PROFILE, MF_MT_SUBTYPE, MF_SA_D3D11_AWARE,
    MFSampleExtension_CleanPoint, MF_TRANSFORM_ASYNC, MF_TRANSFORM_ASYNC_UNLOCK, MF_VERSION,
};
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_MULTITHREADED};
use super::{H264Profile, TARGET_FPS};

impl H264Profile {
    fn mf_value(self) -> u32 {
        match self {
            H264Profile::Main => eAVEncH264VProfile_Main.0 as u32,
            H264Profile::Baseline => eAVEncH264VProfile_Base.0 as u32,
        }
    }
}

fn pack_u64(hi: u32, lo: u32) -> u64 {
    ((hi as u64) << 32) | (lo as u64)
}

/// GPU BGRA->NV12 converter and scaler backed by D3D11 VideoProcessor.
pub struct Nv12GpuConverter {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    video_ctx: ID3D11VideoContext,
    processor: ID3D11VideoProcessor,
    bgra_gpu: ID3D11Texture2D,
    bgra_iv: ID3D11VideoProcessorInputView,
    nv12_gpu: ID3D11Texture2D,
    nv12_ov: ID3D11VideoProcessorOutputView,
    nv12_staging: Option<ID3D11Texture2D>,
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
}

impl Nv12GpuConverter {
    pub fn new(
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        src_w: u32,
        src_h: u32,
        dst_w: u32,
        dst_h: u32,
    ) -> Option<Self> {
        unsafe {
            let video_device: ID3D11VideoDevice = device.cast().ok()?;
            let video_ctx: ID3D11VideoContext = context.cast().ok()?;

            let content_desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
                InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
                InputFrameRate: DXGI_RATIONAL {
                    Numerator: TARGET_FPS,
                    Denominator: 1,
                },
                InputWidth: src_w,
                InputHeight: src_h,
                OutputFrameRate: DXGI_RATIONAL {
                    Numerator: TARGET_FPS,
                    Denominator: 1,
                },
                OutputWidth: dst_w,
                OutputHeight: dst_h,
                Usage: D3D11_VIDEO_USAGE_OPTIMAL_SPEED,
            };

            let enumerator: ID3D11VideoProcessorEnumerator =
                video_device.CreateVideoProcessorEnumerator(&content_desc).ok()?;
            let processor: ID3D11VideoProcessor =
                video_device.CreateVideoProcessor(&enumerator, 0).ok()?;

            let bgra_desc = D3D11_TEXTURE2D_DESC {
                Width: src_w,
                Height: src_h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
                CPUAccessFlags: 0,
                MiscFlags: 0,
            };
            let mut bgra_opt: Option<ID3D11Texture2D> = None;
            device.CreateTexture2D(&bgra_desc, None, Some(&mut bgra_opt)).ok()?;
            let bgra_gpu = bgra_opt?;

            let nv12_desc = D3D11_TEXTURE2D_DESC {
                Width: dst_w,
                Height: dst_h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_NV12,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
                CPUAccessFlags: 0,
                MiscFlags: 0,
            };
            let mut nv12_opt: Option<ID3D11Texture2D> = None;
            device.CreateTexture2D(&nv12_desc, None, Some(&mut nv12_opt)).ok()?;
            let nv12_gpu = nv12_opt?;

            let iv_desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                FourCC: 0,
                ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                    Texture2D: D3D11_TEX2D_VPIV {
                        MipSlice: 0,
                        ArraySlice: 0,
                    },
                },
            };
            let mut iv_opt: Option<ID3D11VideoProcessorInputView> = None;
            let bgra_res: ID3D11Resource = bgra_gpu.cast().ok()?;
            video_device
                .CreateVideoProcessorInputView(&bgra_res, &enumerator, &iv_desc, Some(&mut iv_opt))
                .ok()?;
            let bgra_iv = iv_opt?;

            let ov_desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
                    Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 },
                },
            };
            let mut ov_opt: Option<ID3D11VideoProcessorOutputView> = None;
            let nv12_res: ID3D11Resource = nv12_gpu.cast().ok()?;
            video_device
                .CreateVideoProcessorOutputView(&nv12_res, &enumerator, &ov_desc, Some(&mut ov_opt))
                .ok()?;
            let nv12_ov = ov_opt?;

            let src_rect = RECT {
                left: 0,
                top: 0,
                right: src_w as i32,
                bottom: src_h as i32,
            };
            let dst_rect = RECT {
                left: 0,
                top: 0,
                right: dst_w as i32,
                bottom: dst_h as i32,
            };
            video_ctx.VideoProcessorSetStreamSourceRect(&processor, 0, true, Some(&src_rect));
            video_ctx.VideoProcessorSetStreamDestRect(&processor, 0, true, Some(&dst_rect));
            video_ctx.VideoProcessorSetOutputTargetRect(&processor, true, Some(&dst_rect));

            Some(Self {
                device: device.clone(),
                context: context.clone(),
                video_ctx,
                processor,
                bgra_gpu,
                bgra_iv,
                nv12_gpu,
                nv12_ov,
                nv12_staging: None,
                src_w,
                src_h,
                dst_w,
                dst_h,
            })
        }
    }

    pub fn matches(&self, src_w: u32, src_h: u32, dst_w: u32, dst_h: u32) -> bool {
        self.src_w == src_w && self.src_h == src_h && self.dst_w == dst_w && self.dst_h == dst_h
    }

    /// Copies DXGI `src_tex` into an internal texture and converts BGRA->NV12 on the GPU.
    pub fn convert(&mut self, src_tex: &ID3D11Texture2D) -> Option<&ID3D11Texture2D> {
        unsafe {
            let src_res: ID3D11Resource = src_tex.cast().ok()?;
            let bgra_res: ID3D11Resource = self.bgra_gpu.cast().ok()?;
            self.context.CopyResource(&bgra_res, &src_res);

            let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: ManuallyDrop::new(Some(self.bgra_iv.clone())),
                ..Default::default()
            };
            let res = self.video_ctx.VideoProcessorBlt(
                &self.processor,
                &self.nv12_ov,
                0,
                std::slice::from_ref(&stream),
            );
            ManuallyDrop::drop(&mut stream.pInputSurface);
            if res.is_err() {
                return None;
            }
            Some(&self.nv12_gpu)
        }
    }

    /// Reads the last converted NV12 GPU texture back to a packed CPU NV12 buffer (for SW MFT fallback).
    pub fn copy_nv12_to_cpu(&mut self, out: &mut Vec<u8>) -> bool {
        unsafe {
            if self.nv12_staging.is_none() {
                let desc = D3D11_TEXTURE2D_DESC {
                    Width: self.dst_w,
                    Height: self.dst_h,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_NV12,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Usage: D3D11_USAGE_STAGING,
                    BindFlags: 0,
                    CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                    MiscFlags: 0,
                };
                let mut opt: Option<ID3D11Texture2D> = None;
                if self.device.CreateTexture2D(&desc, None, Some(&mut opt)).is_err() {
                    return false;
                }
                self.nv12_staging = opt;
            }
            let Some(ref staging) = self.nv12_staging else { return false };
            let Ok(dst_res) = staging.cast::<ID3D11Resource>() else { return false };
            let Ok(src_res) = self.nv12_gpu.cast::<ID3D11Resource>() else { return false };
            self.context.CopyResource(&dst_res, &src_res);

            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            if self.context.Map(&dst_res, 0, D3D11_MAP_READ, 0, Some(&mut mapped)).is_err() {
                return false;
            }

            let w = self.dst_w as usize;
            let h = self.dst_h as usize;
            let uv_h = h / 2;
            let pitch = mapped.RowPitch as usize;
            let total_rows = h + uv_h;
            let needed = w * total_rows;
            out.resize(needed, 0);

            let src_ptr = mapped.pData as *const u8;
            for row in 0..total_rows {
                let src_row = std::slice::from_raw_parts(src_ptr.add(row * pitch), w);
                out[row * w..(row + 1) * w].copy_from_slice(src_row);
            }
            self.context.Unmap(&dst_res, 0);
            true
        }
    }
}

/// CPU BT.601 studio-swing BGRA->NV12 conversion with nearest scaling and even dimensions.
pub fn bgra_to_nv12_cpu(
    bgra: &[u8],
    src_w: u32,
    src_h: u32,
    pitch: usize,
    dst_w: u32,
    dst_h: u32,
    out: &mut Vec<u8>,
) {
    let dw = (dst_w & !1).max(2) as usize;
    let dh = (dst_h & !1).max(2) as usize;
    let y_len = dw * dh;
    let uv_len = y_len / 2;
    out.resize(y_len + uv_len, 0);

    let (y_plane, uv_plane) = out.split_at_mut(y_len);
    let sw = src_w.max(1) as usize;
    let sh = src_h.max(1) as usize;

    for y in 0..dh {
        let sy = (y * sh / dh).min(sh - 1);
        let src_row_off = sy * pitch;
        let y_row_off = y * dw;
        let sample_uv = (y & 1) == 0;
        let uv_row_off = (y >> 1) * dw;

        for x in 0..dw {
            let sx = (x * sw / dw).min(sw - 1);
            let p = src_row_off + sx * 4;
            let b = bgra[p] as i32;
            let g = bgra[p + 1] as i32;
            let r = bgra[p + 2] as i32;

            let luma = ((66 * r + 129 * g + 25 * b + 128) >> 8) + 16;
            y_plane[y_row_off + x] = luma.clamp(0, 255) as u8;

            if sample_uv && (x & 1) == 0 {
                // Average the 2x2 block when source is unscaled, or take top-left sample fast
                let u = ((-38 * r - 74 * g + 112 * b + 128) >> 8) + 128;
                let v = ((112 * r - 94 * g - 18 * b + 128) >> 8) + 128;
                uv_plane[uv_row_off + x] = u.clamp(0, 255) as u8;
                uv_plane[uv_row_off + x + 1] = v.clamp(0, 255) as u8;
            }
        }
    }
}

struct ComGuard {
    should_uninit: bool,
}

impl ComGuard {
    fn enter() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        // S_OK (0) or S_FALSE (1) means we hold a ref that must be CoUninitialize'd
        Self {
            should_uninit: hr.0 == 0 || hr.0 == 1,
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe { CoUninitialize() };
        }
    }
}

struct ActivateListGuard {
    ptr: *mut Option<IMFActivate>,
    len: usize,
}

impl Drop for ActivateListGuard {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe {
                let slice = std::slice::from_raw_parts_mut(self.ptr, self.len);
                for item in slice.iter_mut() {
                    let _ = item.take();
                }
                CoTaskMemFree(Some(self.ptr as *const c_void));
            }
        }
    }
}

pub struct H264Encoder {
    transform: IMFTransform,
    codec_api: Option<ICodecAPI>,
    event_gen: Option<IMFMediaEventGenerator>,
    is_async: bool,
    d3d_manager: Option<IMFDXGIDeviceManager>,
    provides_output_samples: bool,
    output_sample_size: u32,
    async_need_input: u32,
    width: u32,
    height: u32,
    bitrate_bps: u32,
    profile: H264Profile,
    mf_started: bool,
    _com: ComGuard,
}

impl H264Encoder {
    /// Creates an H.264 Media Foundation encoder (hardware preferred, software fallback).
    pub fn new(
        width: u32,
        height: u32,
        bitrate_bps: u32,
        d3d_device: Option<&ID3D11Device>,
        allowed_profiles: &[H264Profile],
    ) -> Option<Self> {
        let w = (width & !1).max(2);
        let h = (height & !1).max(2);
        let com = ComGuard::enter();

        unsafe {
            if MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET).is_err() {
                return None;
            }
        }

        let profiles: Vec<H264Profile> = if allowed_profiles.is_empty() {
            vec![H264Profile::Main, H264Profile::Baseline]
        } else {
            allowed_profiles.to_vec()
        };

        // Pass 1: Hardware MFTs; Pass 2: Sync/Async software MFTs
        let passes = [
            (MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER, true),
            (
                MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_ASYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER,
                false,
            ),
        ];

        for &(flags, is_hw) in &passes {
            let out_info = MFT_REGISTER_TYPE_INFO {
                guidMajorType: MFMediaType_Video,
                guidSubtype: MFVideoFormat_H264,
            };
            let mut ptr: *mut Option<IMFActivate> = std::ptr::null_mut();
            let mut count: u32 = 0;

            let enum_ok = unsafe {
                MFTEnumEx(
                    MFT_CATEGORY_VIDEO_ENCODER,
                    flags,
                    None,
                    Some(&out_info),
                    &mut ptr,
                    &mut count,
                )
                .is_ok()
            };
            let list_guard = ActivateListGuard {
                ptr,
                len: count as usize,
            };
            if !enum_ok || ptr.is_null() || count == 0 {
                continue;
            }

            let slice = unsafe { std::slice::from_raw_parts(list_guard.ptr, list_guard.len) };
            for act_opt in slice {
                let Some(activate) = act_opt.as_ref() else { continue };
                for &prof in &profiles {
                    if let Some(mut enc) = Self::try_init_activate(
                        activate,
                        w,
                        h,
                        bitrate_bps,
                        d3d_device,
                        prof,
                        is_hw,
                    ) {
                        enc._com = com;
                        enc.mf_started = true;
                        return Some(enc);
                    }
                    unsafe {
                        let _ = activate.ShutdownObject();
                    }
                }
            }
        }

        unsafe {
            let _ = MFShutdown();
        }
        None
    }

    #[allow(clippy::too_many_arguments)]
    fn try_init_activate(
        activate: &IMFActivate,
        width: u32,
        height: u32,
        bitrate_bps: u32,
        d3d_device: Option<&ID3D11Device>,
        profile: H264Profile,
        _is_hardware: bool,
    ) -> Option<Self> {
        unsafe {
            let transform: IMFTransform = activate.ActivateObject().ok()?;
            let attrs = transform.GetAttributes().ok()?;
            let is_async = attrs.GetUINT32(&MF_TRANSFORM_ASYNC).unwrap_or(0) != 0;
            if is_async {
                attrs.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1).ok()?;
            }

            let d3d_aware = attrs.GetUINT32(&MF_SA_D3D11_AWARE).unwrap_or(0) != 0;
            let mut d3d_manager: Option<IMFDXGIDeviceManager> = None;

            if d3d_aware {
                if let Some(dev) = d3d_device {
                    if let Ok(mt) = dev.cast::<ID3D11Multithread>() {
                        let _ = mt.SetMultithreadProtected(true);
                    }
                    let mut reset_token: u32 = 0;
                    let mut mgr_opt: Option<IMFDXGIDeviceManager> = None;
                    if MFCreateDXGIDeviceManager(&mut reset_token, &mut mgr_opt).is_ok() {
                        if let Some(mgr) = mgr_opt {
                            if mgr.ResetDevice(dev, reset_token).is_ok()
                                && transform
                                    .ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, mgr.as_raw() as usize)
                                    .is_ok()
                            {
                                d3d_manager = Some(mgr);
                            }
                        }
                    }
                }
            }

            // Configure output media type (H.264 Annex B) before input type (NV12)
            let out_type = MFCreateMediaType().ok()?;
            out_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).ok()?;
            out_type.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264).ok()?;
            out_type.SetUINT32(&MF_MT_AVG_BITRATE, bitrate_bps).ok()?;
            out_type.SetUINT64(&MF_MT_FRAME_SIZE, pack_u64(width, height)).ok()?;
            out_type.SetUINT64(&MF_MT_FRAME_RATE, pack_u64(TARGET_FPS, 1)).ok()?;
            out_type
                .SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
                .ok()?;
            let _ = out_type.SetUINT32(&MF_MT_MPEG2_PROFILE, profile.mf_value());
            transform.SetOutputType(0, &out_type, 0).ok()?;

            let in_type = MFCreateMediaType().ok()?;
            in_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).ok()?;
            in_type.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12).ok()?;
            in_type.SetUINT64(&MF_MT_FRAME_SIZE, pack_u64(width, height)).ok()?;
            in_type.SetUINT64(&MF_MT_FRAME_RATE, pack_u64(TARGET_FPS, 1)).ok()?;
            in_type
                .SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
                .ok()?;
            transform.SetInputType(0, &in_type, 0).ok()?;

            let codec_api = transform.cast::<ICodecAPI>().ok();
            if let Some(ref api) = codec_api {
                let _ = api.SetValue(&CODECAPI_AVLowLatencyMode, &VARIANT::from(true));
                if api
                    .SetValue(
                        &CODECAPI_AVEncCommonRateControlMode,
                        &VARIANT::from(eAVEncCommonRateControlMode_LowDelayVBR.0 as u32),
                    )
                    .is_err()
                {
                    let _ = api.SetValue(
                        &CODECAPI_AVEncCommonRateControlMode,
                        &VARIANT::from(eAVEncCommonRateControlMode_CBR.0 as u32),
                    );
                }
                let _ = api.SetValue(
                    &CODECAPI_AVEncCommonMeanBitRate,
                    &VARIANT::from(bitrate_bps),
                );
                let _ = api.SetValue(&CODECAPI_AVEncMPVGOPSize, &VARIANT::from(TARGET_FPS * 10));
                let _ = api.SetValue(&CODECAPI_AVEncMPVDefaultBPictureCount, &VARIANT::from(0u32));
            }

            let out_stream_info = transform.GetOutputStreamInfo(0).ok()?;
            let provides_output_samples =
                (out_stream_info.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32)) != 0;
            let output_sample_size = out_stream_info.cbSize.max(512 * 1024);

            transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)
                .ok()?;
            transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)
                .ok()?;

            let event_gen = if is_async {
                Some(transform.cast::<IMFMediaEventGenerator>().ok()?)
            } else {
                None
            };

            Some(Self {
                transform,
                codec_api,
                event_gen,
                is_async,
                d3d_manager,
                provides_output_samples,
                output_sample_size,
                async_need_input: if is_async { 0 } else { 1 },
                width,
                height,
                bitrate_bps,
                profile,
                mf_started: false,
                _com: ComGuard {
                    should_uninit: false,
                },
            })
        }
    }

    pub fn profile(&self) -> H264Profile {
        self.profile
    }

    pub fn uses_d3d_surface(&self) -> bool {
        self.d3d_manager.is_some()
    }

    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub fn set_bitrate(&mut self, bitrate_bps: u32) {
        if self.bitrate_bps == bitrate_bps {
            return;
        }
        self.bitrate_bps = bitrate_bps;
        if let Some(ref api) = self.codec_api {
            unsafe {
                let _ = api.SetValue(
                    &CODECAPI_AVEncCommonMeanBitRate,
                    &VARIANT::from(bitrate_bps),
                );
            }
        }
    }

    pub fn force_keyframe(&self) {
        if let Some(ref api) = self.codec_api {
            unsafe {
                let _ = api.SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &VARIANT::from(1u32));
            }
        }
    }

    /// Encodes a D3D11 NV12 GPU texture directly when the MFT accepted D3D11, returning `Some(is_keyframe)`.
    pub fn encode_d3d11(
        &mut self,
        nv12_tex: &ID3D11Texture2D,
        pts_hns: i64,
        dur_hns: i64,
        force_idr: bool,
        out_annexb: &mut Vec<u8>,
    ) -> Result<Option<bool>, ()> {
        unsafe {
            let buf = MFCreateDXGISurfaceBuffer(&ID3D11Texture2D::IID, nv12_tex, 0, false)
                .map_err(|_| ())?;
            let sample = MFCreateSample().map_err(|_| ())?;
            sample.AddBuffer(&buf).map_err(|_| ())?;
            let _ = sample.SetSampleTime(pts_hns);
            let _ = sample.SetSampleDuration(dur_hns);
            self.encode_sample(&sample, force_idr, out_annexb)
        }
    }

    /// Encodes a tightly-packed CPU NV12 buffer (`w * h * 3 / 2` bytes), returning `Some(is_keyframe)`.
    pub fn encode_cpu_nv12(
        &mut self,
        nv12: &[u8],
        pts_hns: i64,
        dur_hns: i64,
        force_idr: bool,
        out_annexb: &mut Vec<u8>,
    ) -> Result<Option<bool>, ()> {
        let expected = (self.width as usize) * (self.height as usize) * 3 / 2;
        if nv12.len() < expected {
            return Err(());
        }
        unsafe {
            let buf = MFCreateMemoryBuffer(expected as u32).map_err(|_| ())?;
            let mut ptr: *mut u8 = std::ptr::null_mut();
            buf.Lock(&mut ptr, None, None).map_err(|_| ())?;
            std::ptr::copy_nonoverlapping(nv12.as_ptr(), ptr, expected);
            let _ = buf.Unlock();
            buf.SetCurrentLength(expected as u32).map_err(|_| ())?;

            let sample = MFCreateSample().map_err(|_| ())?;
            sample.AddBuffer(&buf).map_err(|_| ())?;
            let _ = sample.SetSampleTime(pts_hns);
            let _ = sample.SetSampleDuration(dur_hns);
            self.encode_sample(&sample, force_idr, out_annexb)
        }
    }

    fn encode_sample(
        &mut self,
        sample: &IMFSample,
        force_idr: bool,
        out_annexb: &mut Vec<u8>,
    ) -> Result<Option<bool>, ()> {
        out_annexb.clear();
        if force_idr {
            self.force_keyframe();
        }

        if self.is_async {
            self.encode_async(sample, out_annexb)
        } else {
            self.encode_sync(sample, out_annexb)
        }
    }

    fn encode_sync(&mut self, sample: &IMFSample, out_annexb: &mut Vec<u8>) -> Result<Option<bool>, ()> {
        unsafe {
            let mut any_key = false;
            if self.transform.ProcessInput(0, sample, 0).is_err() {
                // Drain output if input queue is full, then retry once
                let _ = self.drain_output(out_annexb, &mut any_key);
                self.transform.ProcessInput(0, sample, 0).map_err(|_| ())?;
            }
            self.drain_output(out_annexb, &mut any_key)?;
            if out_annexb.is_empty() {
                Ok(None)
            } else {
                Ok(Some(any_key || contains_annexb_idr(out_annexb)))
            }
        }
    }

    fn encode_async(&mut self, sample: &IMFSample, out_annexb: &mut Vec<u8>) -> Result<Option<bool>, ()> {
        let Some(ev_gen) = self.event_gen.clone() else {
            return Err(());
        };
        let mut any_key = false;

        // Wait briefly for METransformNeedInput while draining any pending HaveOutput
        let wait_start = std::time::Instant::now();
        while self.async_need_input == 0 {
            if !self.pump_async_events(ev_gen.clone(), out_annexb, &mut any_key)? {
                if wait_start.elapsed() > std::time::Duration::from_millis(80) {
                    return Err(());
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }

        unsafe {
            self.transform.ProcessInput(0, sample, 0).map_err(|_| ())?;
        }
        self.async_need_input = self.async_need_input.saturating_sub(1);

        // Poll briefly for METransformHaveOutput; low-latency encoders emit it within a few ms
        let out_wait = std::time::Instant::now();
        while out_annexb.is_empty() && out_wait.elapsed() < std::time::Duration::from_millis(30) {
            let progressed = self.pump_async_events(ev_gen.clone(), out_annexb, &mut any_key)?;
            if !progressed {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }

        if out_annexb.is_empty() {
            Ok(None)
        } else {
            Ok(Some(any_key || contains_annexb_idr(out_annexb)))
        }
    }

    fn pump_async_events(
        &mut self,
        ev_gen: IMFMediaEventGenerator,
        out_annexb: &mut Vec<u8>,
        any_key: &mut bool,
    ) -> Result<bool, ()> {
        let mut got_any = false;
        unsafe {
            loop {
                match ev_gen.GetEvent(MF_EVENT_FLAG_NO_WAIT) {
                    Ok(ev) => {
                        got_any = true;
                        let ev_type = ev.GetType().map_err(|_| ())?;
                        if ev_type == METransformNeedInput.0 as u32 {
                            self.async_need_input += 1;
                        } else if ev_type == METransformHaveOutput.0 as u32 {
                            self.pull_one_output(out_annexb, any_key)?;
                        }
                    }
                    Err(e) if e.code() == MF_E_NO_EVENTS_AVAILABLE => break,
                    Err(_) => return Err(()),
                }
            }
        }
        Ok(got_any)
    }

    fn drain_output(&self, out_annexb: &mut Vec<u8>, any_key: &mut bool) -> Result<(), ()> {
        while self.pull_one_output(out_annexb, any_key)? {}
        Ok(())
    }

    fn pull_one_output(&self, out_annexb: &mut Vec<u8>, any_key: &mut bool) -> Result<bool, ()> {
        unsafe {
            let caller_sample = if self.provides_output_samples {
                None
            } else {
                let s = MFCreateSample().map_err(|_| ())?;
                let b = MFCreateMemoryBuffer(self.output_sample_size).map_err(|_| ())?;
                s.AddBuffer(&b).map_err(|_| ())?;
                Some(s)
            };

            let mut out_buf = MFT_OUTPUT_DATA_BUFFER {
                dwStreamID: 0,
                pSample: ManuallyDrop::new(caller_sample),
                dwStatus: 0,
                pEvents: ManuallyDrop::new(None),
            };
            let mut status: u32 = 0;
            let res = self
                .transform
                .ProcessOutput(0, std::slice::from_mut(&mut out_buf), &mut status);

            let ret_sample = ManuallyDrop::into_inner(out_buf.pSample);
            let _ret_events = ManuallyDrop::into_inner(out_buf.pEvents);

            match res {
                Ok(()) => {
                    if let Some(sample) = ret_sample {
                        if sample.GetUINT32(&MFSampleExtension_CleanPoint).unwrap_or(0) != 0 {
                            *any_key = true;
                        }
                        let contig: IMFMediaBuffer =
                            sample.ConvertToContiguousBuffer().map_err(|_| ())?;
                        let mut ptr: *mut u8 = std::ptr::null_mut();
                        let mut len: u32 = 0;
                        contig.Lock(&mut ptr, None, Some(&mut len)).map_err(|_| ())?;
                        if !ptr.is_null() && len > 0 {
                            let bytes = std::slice::from_raw_parts(ptr, len as usize);
                            out_annexb.extend_from_slice(bytes);
                        }
                        let _ = contig.Unlock();
                    }
                    Ok(true)
                }
                Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => Ok(false),
                Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                    // Renegotiate current available output type and stop draining for this frame
                    let _ = self.transform.SetOutputType(0, &self.build_out_type()?, 0);
                    Ok(false)
                }
                Err(_) => Err(()),
            }
        }
    }

    fn build_out_type(&self) -> Result<windows::Win32::Media::MediaFoundation::IMFMediaType, ()> {
        unsafe {
            let out_type = MFCreateMediaType().map_err(|_| ())?;
            out_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(|_| ())?;
            out_type.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264).map_err(|_| ())?;
            out_type.SetUINT32(&MF_MT_AVG_BITRATE, self.bitrate_bps).map_err(|_| ())?;
            out_type
                .SetUINT64(&MF_MT_FRAME_SIZE, pack_u64(self.width, self.height))
                .map_err(|_| ())?;
            out_type
                .SetUINT64(&MF_MT_FRAME_RATE, pack_u64(TARGET_FPS, 1))
                .map_err(|_| ())?;
            out_type
                .SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
                .map_err(|_| ())?;
            let _ = out_type.SetUINT32(&MF_MT_MPEG2_PROFILE, self.profile.mf_value());
            Ok(out_type)
        }
    }

}

impl Drop for H264Encoder {
    fn drop(&mut self) {
        unsafe {
            let _ = self.transform.ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0);
        }
        if self.mf_started {
            unsafe {
                let _ = MFShutdown();
            }
        }
    }
}

fn contains_annexb_idr(data: &[u8]) -> bool {
    let mut i = 0usize;
    while i + 4 < data.len() {
        if data[i] == 0 && data[i + 1] == 0 {
            let hdr_idx = if data[i + 2] == 1 {
                Some(i + 3)
            } else if i + 4 < data.len() && data[i + 2] == 0 && data[i + 3] == 1 {
                Some(i + 4)
            } else {
                None
            };
            if let Some(idx) = hdr_idx {
                let nal_type = data[idx] & 0x1F;
                if nal_type == 5 || nal_type == 7 {
                    return true;
                }
                i = idx + 1;
                continue;
            }
        }
        i += 1;
    }
    false
}
} // mod win_video

#[cfg(windows)]
pub use win_video::{bgra_to_nv12_cpu, H264Encoder, Nv12GpuConverter};

pub const H264_PROFILE_MAIN: &str = "avc1.4D0028";
pub const H264_PROFILE_BASELINE: &str = "avc1.42E01F";
#[cfg_attr(target_os = "linux", allow(dead_code))]
pub const TARGET_FPS: u32 = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum H264Profile {
    Main,
    Baseline,
}

impl H264Profile {
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    pub fn codec_string(self) -> &'static str {
        match self {
            H264Profile::Main => H264_PROFILE_MAIN,
            H264Profile::Baseline => H264_PROFILE_BASELINE,
        }
    }
}

/// Computes even-aligned dimensions preserving aspect ratio up to `max_width`.
#[cfg_attr(target_os = "linux", allow(dead_code))]
pub fn even_scaled_dims(src_w: u32, src_h: u32, max_width: u32) -> (u32, u32) {
    let sw = src_w.max(2);
    let sh = src_h.max(2);
    let mw = max_width.max(2);
    let (w, h) = if sw <= mw {
        (sw, sh)
    } else {
        let scaled_h = ((sh as u64) * (mw as u64) / (sw as u64)) as u32;
        (mw, scaled_h.max(2))
    };
    ((w & !1).max(2), (h & !1).max(2))
}
