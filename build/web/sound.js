// Resume all Web Audio contexts on first user interaction.
// Required because browsers (Chrome/Safari/Firefox) suspend AudioContexts
// until the page receives a user gesture, which would break bevy_audio
// playback on the very first scene.
(function () {
    if (typeof window === "undefined") return;

    const audioCtor = window.AudioContext || window.webkitAudioContext;
    if (!audioCtor) return;

    const contexts = new Set();
    const Original = audioCtor;
    const Patched = new Proxy(Original, {
        construct(target, args) {
            const ctx = new target(...args);
            contexts.add(ctx);
            return ctx;
        },
    });
    Patched.prototype = Original.prototype;
    window.AudioContext = Patched;
    if (window.webkitAudioContext) window.webkitAudioContext = Patched;

    const tryResume = () => {
        let allRunning = true;
        for (const ctx of contexts) {
            if (ctx.state !== "running") {
                ctx.resume().catch(() => {});
                if (ctx.state !== "running") allRunning = false;
            }
        }
        if (allRunning && contexts.size > 0) {
            for (const evt of ["click", "contextmenu", "auxclick", "dblclick",
                "mousedown", "mouseup", "pointerup", "touchend", "keydown", "keyup"]) {
                window.removeEventListener(evt, tryResume, true);
            }
        }
    };

    for (const evt of ["click", "contextmenu", "auxclick", "dblclick",
        "mousedown", "mouseup", "pointerup", "touchend", "keydown", "keyup"]) {
        window.addEventListener(evt, tryResume, true);
    }
})();
