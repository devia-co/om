// YouTube's own player, with its controls hidden: om draws its own.
function onYouTubeIframeAPIReady() {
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
          seek: function (seconds) { made.seekTo(seconds, true); }
        };
        ready(made.getDuration());
      },
      onError: function (event) { tell({ kind: "refused", code: event.data }); }
    }
  });
}
var script = document.createElement("script");
script.src = "https://www.youtube.com/iframe_api";
script.onerror = function () { tell({ kind: "refused", code: 0 }); };
document.head.appendChild(script);
