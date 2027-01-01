// A player of nothing, for the apps' tests: a clock that runs while it is
// playing, so that no test depends on YouTube or on the network.
(function () {
  var length = /*LENGTH*/ / 1000;
  var at = /*START*/;
  var since = null;
  var now = function () { return since === null ? at : Math.min(length, at + (Date.now() - since) / 1000); };
  document.getElementById("player").id = "stage";
  player = {
    at: now,
    playing: function () { return since !== null && now() < length; },
    play: function () { if (since === null) { since = Date.now(); } },
    pause: function () { at = now(); since = null; },
    seek: function (seconds) { at = Math.max(0, Math.min(length, seconds)); if (since !== null) { since = Date.now(); } },
    captions: function (shown) { said(shown); }
  };
  var said = function (captions) {
    document.getElementById("stage").textContent = captions ? "stand-in video, with captions" : "stand-in video";
  };
  said(false);
  ready(length);
})();
