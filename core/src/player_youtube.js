// YouTube's own player, with its controls hidden: om draws its own.
function onYouTubeIframeAPIReady() {
  // Captions are shown only when asked for. The player brings them in by
  // itself for some videos, at moments it does not always announce, so it
  // is looked at again and again and told each time (issue 162).
  var captions = false;
  // The captions the player chose by itself, which are the ones shown
  // when they are asked for.
  var chosen = null;
  var track = function () {
    var now = made.getOption && made.getOption("captions", "track");
    return now && now.languageCode ? now : null;
  };
  var quiet = function () {
    if (!made.getOptions || made.getOptions().indexOf("captions") < 0) { return; }
    var now = track();
    if (!captions && now) {
      chosen = now;
      made.setOption("captions", "track", {});
    }
  };
  var made = new YT.Player("player", {
    videoId: "/*VIDEO*/",
    host: "https://www.youtube-nocookie.com",
    playerVars: { controls: 0, playsinline: 1, rel: 0, fs: 0, start: /*START*/, origin: location.origin },
    events: {
      onReady: function () {
        player = {
          at: function () { return made.getCurrentTime(); },
          playing: function () { return made.getPlayerState() === 1; },
          play: function () { made.playVideo(); },
          pause: function () { made.pauseVideo(); },
          seek: function (seconds) { made.seekTo(seconds, true); },
          captions: function (shown) {
            captions = shown;
            // Asked for: brought in, and the ones the player had chosen by
            // itself put back, if it had chosen any.
            if (shown) { made.loadModule("captions"); }
            if (shown && chosen) { made.setOption("captions", "track", chosen); }
            quiet();
          }
        };
        ready(made.getDuration());
        setInterval(quiet, 500);
      },
      onApiChange: quiet,
      onStateChange: quiet,
      onError: function (event) { tell({ kind: "refused", code: event.data }); }
    }
  });
}
var script = document.createElement("script");
script.src = "https://www.youtube.com/iframe_api";
script.onerror = function () { tell({ kind: "refused", code: 0 }); };
document.head.appendChild(script);
