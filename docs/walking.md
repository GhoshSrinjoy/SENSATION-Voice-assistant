# On foot

This page tells how to use the command on a computer that you carry while you walk. [The main page](../README.md) tells how to install it. For the app, see [On your phone](phone.md).

Load a map of your region first. Any region of [Geofabrik](https://download.geofabrik.de) works.

```sh
sensation map bremen
sensation
```

Then type a question and press Enter. An empty line asks what is in front of you. Every line of output is one plain sentence, so a screen reader or a braille display can follow it. The voice of your system speaks as well, and a warning interrupts everything else.

| Command | Meaning |
|---|---|
| `sensation --camera 1 --gps com3` | another camera, and a GPS receiver at a serial port |
| `sensation --gps tcp:192.168.1.5:11123` | positions from a phone that shares its GPS |
| `sensation --quiet` | writes the sentences without speaking |
| `sensation --camera walk.mp4 --gps walk.gpx` | a recorded walk instead of a camera and a receiver |
| `sensation look photo.jpg` | what is in this picture? |
| `sensation look photo.jpg "What color is the door?"` | a question about it, with the option full |
| `sensation replay bremen walk.gpx` | what would the map have said on this walk? |
| `sensation validate walk.mp4 marks.csv` | how many dangers in a recorded walk were announced in time? |

## Carry the camera

The camera belongs on the chest and looks straight ahead. It has to see the ground a few meters in front of you, because the ground tells it where you walk. If something close hides the ground, such as a wall, that is a warning of its own. After some seconds without the ground it says that it cannot warn you.

* `--view 78` is how many degrees the camera sees along the longer side of its picture, so the number stays the same if you hold a phone upright. Without it, 65 is assumed, which fits most laptops and phones. **If all distances are too long, this number is too small,** and the other way round.
* `--height 1.2` is how many meters the camera is above the ground. Without it, it begins with 1.3 and finds out the rest while you walk.

An urgent warning is short: "Careful, person ahead!" or, without a name, "Careful, something ahead!". It means that you would meet within about two seconds. What is still farther away is said more calmly: "Bench slightly right, about 4 meters." Below three meters it says half meters too.

## Go to a place

Ask in English or German. Everything happens on the map in your computer, so nobody learns where you want to go.

| You say | What happens |
|---|---|
| "Where is the nearest bus stop?" | up to three places with their distance and direction |
| "Take me there", "Take me to Main Street 7", "Bring mich zum Bahnhof" | it plans the way and announces every turn twice, some meters before and at the corner |
| "Take me to the station without steps" | another way, if there is one. `--no-steps` does that always |
| "How far is it?" | the rest of the way and the next turn |
| "Stop the route" | it only announces what comes, as before |
| "Remember this place as home", "Take me home", "Take me back" | your own places are in one file on your computer. "Back" is where you started |

It never tells you what a traffic light shows, whether a street is free or whether a car is coming, and it does not let a model guess that either.

An answer sounds like this:

> The way to station Bremen Hauptbahnhof: 1100 meters, about 18 minutes. First 90 meters along Am Markt, then turn right into Sögestraße.

It prefers paths, pavements and crossings with a traffic light to short cuts over busy roads, and it says how many flights of steps and how many busy roads without a known traffic light are on the way. If you leave the way, it notices that after about 30 meters and plans a new one. `sensation way --from 53.0759,8.8072 Hauptbahnhof` shows a way before you walk it.

This is what the map suggests. It does not know building sites, parked cars or locked gates, and at the end you are near the place and not at its door.

## When something is missing

It says when it cannot help: no position, a dark or covered lens, a camera that gives no pictures or does not see the ground, or a computer that has become too slow. While that lasts, it says it again after half a minute and then less and less often. If the graphics processor gets busy, gets hot or fails, the main processor goes on, as long as it was fast enough at the setup. A part that has crashed is started again, and if a model does not answer for three seconds, you hear that too. If the program cannot start at all, it says why. And if its packages are gone, for example after an update of Python, it installs them again.

`sensation doctor` looks at every part, such as the models, the map, the camera, the receiver and the voice, and says what to do about a problem.

## Test it on your own streets

Record a walk with somebody who can see, and write down the moments when the walker would have touched something, one in each line:

```
# seconds or minutes:seconds, and what it was
12.4, pole
1:07.5, bicycle
```

`sensation validate walk.mp4 marks.csv` plays the video as if it was live and says how many of them were announced, how many seconds before, and how many warnings came without a reason. `--latency 300` shows the same for a slower device that needs 300 milliseconds for a picture.

## Use a detector of your own

`sensation setup --model walk.onnx` tries your model before the public ones, with the same checks. The newest one comes first. `--model none` goes back. The model takes pictures as `pixel_values` with numbers from 0 to 1 and returns `logits` and `pred_boxes`, like the detectors DETR, RT-DETR and D-FINE. The file needs a note (`metadata_props`) called `labels` with the names of its classes as a list in JSON. A second note `quality`, such as `{"640": 86, "512": 85.8}`, says which input size is the best. A third note `limits`, such as `{"Pole": 0.65}`, says how sure the model has to be before it names this class. Without it, that is 0.5.
