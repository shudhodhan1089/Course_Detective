# Source evidence and video playback

Start with rights-cleared, user-provided SRT or WebVTT and manually supplied attribution. Timestamped evidence is the basis for generated lessons, citations and replay. Use manual chapters when captions are unavailable. Keep official API metadata refreshable when that integration becomes available.

The source spike verified the Blender Foundation's Sintel captions and the corresponding official YouTube upload. NASA's official SRT exposed blank timed blocks. The importer validates their timestamps and omits them from evidence. It still rejects tracks with no usable cues. [Sintel release](https://durian.blender.org/wp-content/content/download.html) · [NASA source record](https://svs.gsfc.nasa.gov/13013/)

Use YouTube's official IFrame player in WKWebView and WebView2. The probe checks actual playback from a nonzero seek and pauses at the segment boundary. Use a timestamped browser fallback when embedding fails. The product streams from YouTube and stores references and timestamps locally.

The Windows operator reported a pass for Sintel with the published English SRT and a 2:09–2:19 lesson. The checks covered caption import, native seek and pause, and the timestamped YouTube browser link.

See [[Phase 0 evidence and open checks]], [[Desktop architecture]] and [source ingestion directive](../directives/ingestion.md).
