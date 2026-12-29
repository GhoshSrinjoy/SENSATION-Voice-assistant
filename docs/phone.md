# On your phone

This page tells how to get the app for Android, what happens at the first start, and how to walk with it. The app has the same engine as the program for the computer, so both say the same.

> **It cannot know whether a way is free or whether you can cross a street, and it never says so.** The warnings were only checked with recorded walks and measured pictures, and not yet on the street by somebody who depends on them. Try the app first where you know every step, and keep using your cane, your dog and your ears.

## What you need

* A phone with Android 8 or newer and a 64-bit processor. Nearly every phone of the last years has one.
* About 250 MB of free space, and for a moment also room for the file of your region, for example 100 MB for Berlin. The first start needs a network connection. After that it works without one.
* For the warnings of the camera, a phone that is fast enough. The app measures yours and tells you the result. With less than 3 GB of memory it recommends the map alone.
* Headphones that leave your ears open, and something to hang the phone around your neck.

## Get the app

<a href="https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant/releases/latest/download/SENSATION.apk"><img src="images/download.png" width="340" alt="Download the app for Android 8 or newer"></a>

1. Open this page on your phone and touch the button. The file has 60 MB. If the browser asks whether you want to keep it, choose "Download anyway" or "Keep". It asks that because the app does not come from a store.
2. Open the file: touch "Open" in the message of the browser. If it is gone already, take the file from the list of your downloads. The menu of the browser has it, and so has the app "Files".
3. The first time, your phone says that it is not allowed to install apps from this source. Choose "Settings" and switch on "Allow from this source". Then the phone goes back to the app.
4. Choose "Install" and then "Open". From here on the app speaks. You can switch "Allow from this source" off again.

If you read this on a computer, point the camera of your phone at this picture. It leads to the same file:

<img src="images/code.png" width="180" alt="A square code for the camera of a phone, with the address of the app.">

**A newer version** installs over the old one and keeps your settings, your places and the map. The app does not look for one by itself. [All versions](https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant/releases) tells what is new.

**Is it the right file?** `apksigner verify --print-certs SENSATION.apk` has to show this SHA-256 of the signature: `576b4efbce3718c1ec1c89fe036a15f14bdaf46320780a72af58fd896eb487a3`.

**Between two versions** GitHub builds the app after every change and keeps it for 90 days. Open the [newest builds](https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant/actions/workflows/package.yml?query=branch%3Amain+is%3Asuccess), choose the first one and load "Android app" at the end of its page. You have to be signed in to GitHub for that. Each of these builds has another signature, so you have to remove the app before you can install one. You can also [build it yourself](https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant#build-and-test).

The app is in no store yet. In January 2027 Google [begins to ask for a registered developer](https://developer.android.com/blog/posts/android-developer-verification-2027) in all countries, first in the stores and over several months for apps from everywhere else too. SENSATION is not registered yet. After that, such an app can still be installed from a computer with `adb`, or after a [setting on the phone](https://developer.android.com/developer-verification/guides/faq) that takes a restart and a day of waiting.

## The first start

Every page is spoken, and you do not need the screen. There are three ways to answer:

* **The volume buttons.** Hold one of them for a second to take what was said first, which is what the app recommends. A short press on the lower one says the next choice, and one on the upper one the choice before. Every page also has "Say it again", "Quieter" and "Louder".
* **Speak.** As soon as you have allowed the microphone, say the name of the choice after the short sound, or "yes", or "repeat". German works as well.
* **Touch.** The recommended button is always at the bottom of the screen and as wide as the screen. The other choices are above it. Touch the text at the top to hear it again.

If TalkBack is on, it reads the pages, and the app itself stays quiet until you walk. TalkBack also keeps the volume buttons for itself as long as the screen is on.

These pages come one after the other:

1. **Welcome.** What the app does, and what it cannot do.
2. **You can talk to me.** It asks for the microphone, and says before that whether your phone understands speech by itself or sends it to its maker.
3. **Your phone.** How many processor cores and how much memory it has, what the app recommends for it, and how much it has to load: 42 MB for the camera. If you do not use Wi-Fi at that moment, it says so.
4. **The camera, your position, a notification.** One page for each, and it says why it needs it. You can go on without any of them.
5. **The map.** "You are in Berlin, Germany. I load a file with 100 megabytes and make a map of everything within 15 kilometers around you."
6. **I prepare everything.** It loads, makes the map and measures for one to three minutes how fast the phone is. The result is a sentence such as "The camera can warn you about things in the way and say what they are." or "The camera can say what is in front of you, but this phone is too slow to warn you." If the network is gone, it waits and then goes on where it was.
7. **How to carry the phone.** See below.

After pages 2 and 4 Android itself asks whether you allow it. These questions come from the phone and not from the app. **Only TalkBack reads them aloud, and the volume buttons cannot answer them.** So turn it on for the first start: tell the assistant of your phone to turn on TalkBack. If the [shortcut for it](https://support.google.com/accessibility/android/answer/6007100) is switched on, holding both volume buttons for three seconds does the same. Or let somebody who can see press "Allow". For the position, choose the precise one.

## Walk

Hang the phone around your neck or put it into a chest pocket, upright, so that the camera on its back looks straight ahead and nothing covers it. How high it hangs is up to you: the app finds that out from the ground and remembers it. Choose "Start", lock the screen and go. It goes on while the screen is off.

**Ask it something:** hold a volume button for a second or press the button of your headphones. Both work while the screen is off and the phone is locked. The big button at the bottom of the screen and the notification do the same. Wait for the short sound, then speak. Press again if you have changed your mind.

**Without speaking:** a short press on a volume button goes through what you can choose, and holding one takes it: "What is in front of me?", "Where am I?", "What comes next?", "What is around me?", "Say it again", "End the walk", "Quieter" and "Louder". To end the walk you have to hold the button once more. So while you walk, the volume buttons choose something, and the volume is one of the choices. That stays so if another app plays music. During a phone call they change its volume as always. If you want them as they were all the time, switch off "Choose with the volume buttons" in the settings.

Some phones with Android 12 to 15 keep the volume buttons for themselves while the screen is off. If yours is one of them, the app tells you before you start. Then the button of the headphones and the notification still work.

| You say | What you hear |
|---|---|
| "Where am I?", "Wo bin ich?" | the street, the next house number, the district and the town, and how exact that is |
| "What is in front of me?", "Was ist vor mir?" | what the camera sees now, with distances |
| "What is around me?" | shops, stops and other places near you |
| "What comes next?" | the next crossing, steps or turn |
| "Where is the nearest bus stop?", "Wo ist die nächste Apotheke?" | up to three places with their distance and direction |
| "Take me there", "Bring mich zum Bahnhof" | the way, and then every turn twice: some meters before and at the corner |
| "How far is it?", "Stop the route" | the rest of the way, or no more turns |
| "I live at Main Street 7", "Remember this place as home", "Take me home" | your own places. They stay on the phone |
| "Say that again" | the last answer or the last news of the way |
| "What time is it?", "How full is the battery?" | just that |
| "Help" | everything that you can ask |

It listens in German if your phone is set to German, and in English otherwise. It answers in English.

**Warnings come first.** "Careful, person ahead!" interrupts everything, and the phone vibrates three times. If a warning interrupts an answer, the answer goes on where it was. What is less urgent vibrates once. Music gets quieter while the app speaks.

**Inside of a building** satellites hardly reach your phone. Then the app takes the position that the phone knows from Wi-Fi and mobile networks, or the last one from before, and says how old it is and how wrong it can be. An answer sounds like this: "Near Hermannplatz 2, in Neukölln, Berlin. The position can be wrong by 45 meters." So it knows the region and the street but not always the house. Next to a window it gets better. If you say your address once with "I live at", it knows exactly where your home is.

**You always know whether it works.** It says when the camera sees nothing or does not see the ground, when there is no position, when the phone has become too slow, and when the battery has 20, 10 and 5 percent left. If the app ends without being asked, the phone vibrates and says: "SENSATION has stopped. Nothing warns you now."

In the settings you can choose to hear only important sentences, to avoid steps, to load the map for the place where you are now, and to set everything up again.

## The voice and the speech recognition

The app has no voice of its own. It speaks with the one that is chosen on your phone, for example the one from Google or Samsung, and as fast as you have set it there. If that one speaks no English, the app looks for another one. If there is none, it shows a button that leads to the settings where you can load one. As soon as a voice is there, it speaks by itself.

The most frequent warnings are prepared as sounds with the same voice, so that they begin at once.

At the start of a walk and whenever you connect headphones, it makes the volume for media louder if it is so low that nobody could hear a warning next to a street. After that you can change it as you like, but not down to silence, because then you would miss the next warning.

It understands you with the speech recognition of your phone. Many phones with Android 12 or newer can do that without a network, and then the app never uses one for it. On others, what you say may go to the maker of the speech recognition. The app tells you before you allow the microphone. Without any speech recognition the warnings and the news of the map still come, but you cannot ask anything.

## What leaves the phone

The app itself sends nothing: not where you are, not what the camera sees, and not what you say. Only the speech recognition of some phones does, see above. Pictures are never kept, and your places and the map are not part of a backup. The app only loads: the names of things for the camera from [Hugging Face](https://huggingface.co), and the map from [Geofabrik](https://download.geofabrik.de). Like every website, these two see your internet address, and Geofabrik sees which region you load.

The program that runs the models, ONNX Runtime, can tell its makers how it is used. The app leaves out the part that does this on Android, and switches it off in the rest.

## If distances are wrong or warnings come late

The app measures with the camera alone, so it has to know how wide your lens sees. It asks the phone for that, and not every phone answers right. "Settings", "About this app" and "Numbers for helpers" show what your phone has said on the last walk: its model, the lens, how high the camera hung, how long a picture took, and whether the volume buttons work while the screen is off. Nothing in there tells where you were or what the camera saw. "Send these numbers" hands them to another app of your phone, for example to write a message with them. Please [tell them here](https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant/issues) together with what was wrong, for example "It said 5 meters, and the door was 2 meters away".

## If the walk ends by itself

Some phones close apps that work in the background, to save battery. Open the settings of Android, then Apps, SENSATION, Battery, and choose "Unrestricted". The names differ from maker to maker, and [Don't kill my app](https://dontkillmyapp.com) has them for most phones.

## What was tested and what was not

* The whole first start by voice, by touch, with the volume buttons alone and with the gestures of TalkBack, and walks with questions, a locked screen, the volume buttons, headphones with a button, a phone call, music from another app, no network, no position, no voice and a driver that hangs. All of that on virtual phones with Android 9 and 16.
* The distances with pictures of flats that a laser scanner has measured, and the warnings with recorded walks, as they are and as upright cutouts like the picture of a phone around the neck. [How well and how fast](measurements.md) has the numbers.
* What the phone feels as up, with a virtual phone that looked up and down, leaned, and lay on both sides.
* Every change is built and started automatically on virtual phones with Android 8 and 16.
* **On a real phone** version 2.1 was tried, and its distances were wrong. Its model for distances was made for streets, and in rooms it said 2.6 times too much. That is why this version has a new one. It was measured as described above, but not yet on a real phone. The numbers for helpers show whether yours tells the truth about its lens.
* Not tested: a real loudspeaker next to a real street, and above all people who depend on it. If you try it, please [tell what happened](https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant/issues).

The app cannot read text aloud or describe a picture yet. The computer can, because it has more memory for a bigger model. There is no app for the iPhone yet.
