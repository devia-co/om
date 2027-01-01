// YouTube's own player, with its controls hidden: om draws its own.
function onYouTubeIframeAPIReady() {
  // Captions are shown only when asked for. The player brings them in by
  // itself for some videos, and is told again each time it does.
  var captions = false;
  var quiet = function () {
    var has = made.getOptions && made.getOptions().indexOf("captions") >= 0;
    if (!captions && has) { made.unloadModule("captions"); }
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
            if (shown) { made.loadModule("captions"); } else { quiet(); }
          }
        };
        ready(made.getDuration());
      },
      onApiChange: quiet,
      onError: function (event) { tell({ kind: "refused", code: event.data }); }
    }
  });
}
var script = document.createElement("script");
script.src = "https://www.youtube.com/iframe_api";
script.onerror = function () { tell({ kind: "refused", code: 0 }); };
document.head.appendChild(script);
