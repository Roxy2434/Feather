# Continuous mpv backend policy guard

Normal worker has no enabled feature defaults and does not compile the diagnostic control-slot reader/mutation. `diagnostic-faults` is a separate build under target-diagnostic; never copy it into performance/default runtime. Both check/test/release build locked/offline with the existing dependencies; no dependency was added.

Guard samples every300ms while normal work proceeds, including pause. It checks actual hwdec-current=d3d11va,current-vo=gpu-next, and the eight HIGH_OPTIONS effective values in guard.rs. Those include framedrop=no,interpolation=no,spline36/spline36/mitchell,auto dither,no zero-copy,and stretch keepaspect=no. Initial readiness requires a healthy guard observation, not just option requests.

Actual explicit backend or High-option mismatch fails immediately, even during a loop transition. vo-configured unknown/missing is not false/healthy. Missing backend properties while VO is configured fail. The sole grace case is explicit vo-configured=false with loop-file=inf and loop-transition evidence(eof/seeking/source-clock wrap). It publishes transient status and has a1500ms monotonic deadline. Repeated evidence does not reset the deadline; only a genuine healthy observation ends a transient. Wrong hwdec/VO or High options never get a grace interval. This is sampling/fail-stop, not proof that no mismatch can exist between observations.

## Additional shared metadata slots

Old16..26 meanings remain unchanged; no Present/samplePTS counters are invented.

| Slot | Meaning |
| --- | --- |
|27|Guard observation count, independent of frames/status polls|
|28|Last observation GetTickCount64 milliseconds|
|29|Typed failure code,0when healthy/transient|
|30|1healthy,2explicit bounded transient,3failed;0before first observation|
|32|**Diagnostic build only**: write1after readiness to request one real libmpv framedrop=vo mutation. Normal binary never reads this slot.|

Failure publication stores reason/status then immediately process-exits79, bypassing potentially blocking mismatched libmpv shutdown. The owning Blood controller detects79; it must report policy failure, not reinterpret it as a GPU fence timeout or successful playback. Mapping owner may retain slots after exit for the native diagnostic test.

Codes:101wrong hwdec,102wrong VO,103missing configured backend,104backwards guard clock,105not-configured with looping off,106no explicit loop evidence,107transient timeout,108vo-configured unavailable,200wrong option-vector shape,201..208effective option missing/mismatch in HIGH_OPTIONS order. Failure is latched.

Diagnostic injection changes the real mpv property through set_property_string, then relies on ordinary readback/policy to detect it; it does not forge a verdict or frame status. A DIAGNOSTIC_FAULT log records requested/observed option. Native media/fault testing is coordinated separately by the parent; unit tests use the pure policy state machine only and do not exercise GPU/foreground.

Desktop verify/Drop additionally check HWND PID ownership before reuse/destroy. Placement/noactivate/parent lookup are unchanged. DLL SHA guard is retained. Source identity locking across validation/playback belongs to the parent Blood-controller change, not duplicated here.
