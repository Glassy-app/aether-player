# Known Limitations

Honest engineering notes — each item explains the constraint and the chosen
trade-off rather than hiding it.

1. **No floating UI over the video in fullscreen.** Panels (playlist, audio,
   subtitle, settings, info, enhancement) dock to a side and shrink the video
   surface; transient feedback (seek delta, volume, delays) uses mpv's OSD.
   Rationale: the child-HWND architecture guarantees zero-copy GPU video and
   crisp UI; layered transparent windows over a D3D11 child would fight the
   compositor and drop frames on weak iGPUs.

2. **Secondary subtitle styling is mpv-limited.** Two subtitle tracks can show
   simultaneously with independent delay and position, but mpv exposes one
   styling set (`sub-*`) plus `secondary-sub-pos` / `secondary-sub-delay` /
   `secondary-sub-visibility`. Per-track independent fonts are not possible
   through libmpv.

3. **AI upscaling is a documented future module, deliberately not included.**
   The default build ships traditional sharpening and mpv's high-quality GPU
   scaling (gpu-next/libplacebo). A real AI pipeline (ONNX Runtime + a
   Real-ESRGAN-class model) would add hundreds of MB and needs explicit user
   action per file; it must never run automatically. The Enhancement panel
   clearly labels what is traditional filtering.

4. **4K/8K playback depends on the codec and the GPU**, not on Aether. On the
   spec target (i3-12100, UHD 730): 1080p H.264/HEVC hardware decode is
   smooth; 4K HEVC 10-bit hardware decode works on UHD 730; 4K AV1 is *not*
   hardware-decoded on that GPU and will use the CPU (Alder Lake iGPU does
   support AV1 only on UHD 770-class). The player surfaces the active decoder
   so users can see what is happening.

5. **HDR is displayed as metadata** (PQ/HLG detection in the info overlay);
   tone-mapping quality is whatever mpv/libplacebo provides on the current
   display. No custom HDR pipeline is implemented.

6. **Windows-only video surface.** Linux builds compile for engine/UI
   development but render audio-only (the Win32 child-HWND embedding is the
   product's rendering architecture).

7. **File associations** are implemented as OpenWith registrations (safe,
   reversible); Windows may still show its "How do you want to open this?"
   dialog until the user confirms. Setting associations without user consent
   would be hostile behavior.

8. **libmpv feature availability varies by build.** The vendored official
   mpv v0.42.0 DLL includes gpu-next, lavfi filters and vo/image. If a user
   swaps in a reduced DLL, color-temperature / noise-reduction sliders
   disable themselves with an explanatory message instead of failing silently.
