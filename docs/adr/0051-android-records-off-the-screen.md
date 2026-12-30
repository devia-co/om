# 0051. On Android, a voice note goes on with om off the screen

Date: 2026-12-30
Status: accepted

## Context
Android stops an app from hearing the microphone once it is out of sight. A voice note stopped being heard, without saying so, when the person looked at another app or the screen turned off. Long notes are exactly the ones during which that happens.

Android's own answer is a service that runs "in the foreground": the app declares what it is doing (here, using the microphone), and the phone shows a notice for as long as it does.

## Decision
- **A service of that kind runs from the moment a voice note starts until it ends**, however it ends. It records nothing itself: the microphone and the shared core do, as before.
- **The notice says om is recording and has a Stop button**, which does what the button on the screen does: the note is added to the log. Touching the notice opens om.
- **The phone asks once whether om may show notices.** The recording goes on whatever the answer; refused, Android still lists om among the apps that are running.
- **A recording can only be started with om on the screen.** That is Android's rule for this kind of service, and the only way the app offers.

## Consequences
- Three more permissions are declared: to run such a service, to run one for the microphone, and to show notices.
- The end-to-end journey checks that the notice is there while recording, stays with om off the screen, and goes when the note ends. Its microphone is a made-up tone, so it cannot show that the real one keeps being heard out of sight: the owner tries that on his phone.
- If Android ends the app outright, the note being recorded is still lost. Keeping it is a step of its own, in the core, in the plan.
