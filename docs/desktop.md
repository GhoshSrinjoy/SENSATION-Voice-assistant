# At a computer

The voice assistant for the desktop listens and speaks. It opens programs, reads text aloud, sets alarms, describes pictures and controls the computer. It understands English and works on Windows and on Linux.

```sh
sensation setup desktop      # adds it
sensation desktop practice   # try it: it listens and speaks, but only says what it would do
sensation desktop run        # it does what you say
```

The setup loads the models for speech and pictures and checks every file. If your package does not contain the finished program, the setup builds it on your computer. That needs [Rust](https://rustup.rs) and about 4 GB of disk space for some minutes, on Windows also the C++ build tools, and on Linux pkg-config and the headers of ALSA.

## What you can say

Say "Sensation" first, or press Ctrl, Alt and the space bar on Windows. You can interrupt it at any time.

* "What time is it?", "Set a timer for ten minutes"
* "Open Firefox", "What is open?", "Close it", "Show the desktop"
* "Read this window", "Read the clipboard", "Where am I?" for the button or field that you are on
* "Type", and what to write. "Press control S"
* "What is in front of me?", "Read the text in front of me", "Take a photo", and then more questions about the same picture
* "Volume up", "Talk faster", "Battery", "Lock the computer"

"Help" tells more. Before it shuts the computer down or ends a program by force, you have to say a whole sentence:

```
$ sensation desktop text
Practice mode: nothing is really carried out. Type what you would say.
> what time is it
11:37 AM
> set a timer for ten minutes
Timer for 10 minutes is running.
> shut down the computer
Shut down the computer? If yes, say: confirm shut down.
> yes
Not done.
```

`text` is the same conversation with the keyboard. `sensation desktop text real` carries it out.

## More commands

| Command | What it does |
|---|---|
| `sensation desktop look photo.jpg` | describes a picture |
| `sensation desktop look photo.jpg read` | reads the text in it |
| `sensation desktop look photo.jpg "What color is the door?"` | answers a question about it |
| `sensation desktop understand` | shows how it understands typed sentences |
| `sensation desktop setup graphics` | uses the graphics card for pictures |

## Settings

`settings.txt` in the data folder holds the speed of the voice, the clock, the camera, the key and the number of processor cores. The internet is switched off there. If you switch it on, only the question "Where am I?" uses it.

## Its limits

Speech recognition makes mistakes. A sentence that it does not know is never carried out: it says what it has heard, and that it does not know it. Get to know it with `practice` before you let it do things.
