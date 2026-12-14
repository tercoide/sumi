# Questions for Martin (collected while working alone, 2026-12-10 to 12-11)

Answer when you can; each says what I did meanwhile.

## sumi-2d
(Answered 2026-12-11: paste images yes, partial text formatting yes, image transparency no. Both done; see port notes.)

## Walking people (2026-12-11)
- The people and their paths are stored in new keys of the project file (`Preset`, `Height`, colours on a sprite; `figures` on a scene). The Gambas sumi-e will ignore them and may drop them if it saves the file. Is that fine, or should figures go in a separate file next to the project?
separate, as assets
- The person is one low poly skeleton of boxes with no face. Do you want more kinds (a seated or standing person, a dog, a car on a path) and a real mesh with a skin instead of boxes?
real mesh, the skeleton will define the movement

## Models tools left greyed (2026-12-11)
- Ellipse, Spline, Point, 3D text, Mesh and NURBS need new entities that the 3D view doesn't draw yet. . Which of them do you want first for the hotel? (My guess: Spline and Ellipse.) 
all
- Shell with open faces (the Gambas tool) needs an engine that sumi-e's Rust doesn't have; the closed shell is there through Offset.
do it

## What I did not do on 2026-12-12, and a question for each
- **AI buttons:** the Gambas program sends your request to the Claude API with your key. Do you want that in sumi-e (Rust) too, with the key kept in `config.json`? I did not add anything that sends data out for you.
yes
- **Sounds in the scene:** playing needs an audio library (rodio or cpal). Is it OK to add one to the workspace?
yes
- **VR:** I need the headset and runtime to try it; when you can, tell me which (the Gambas notes say WiVRn and a Quest 3S).
those
- **3D text, Mesh, NURBS surface and "NURBS from faces":** which do you really use? Each is a new kind of entity to draw and save.
3d text and nurbs
- **Poly Haven:** it contacts api.polyhaven.com and downloads the models you choose. Fine as it is?
yes
