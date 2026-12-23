---
name: use-camera
description: Lists cameras and takes a picture. Use when the user asks to use the webcam, take a photo, or see the camera.
compatibility: Useless OS. The mind requests typed body actions. There is no shell.
---

# use-camera

When the user asks which cameras are attached, ask the body for cam.list.
When the user asks to take a picture, use the webcam, or see the camera, ask the body for cam.snap.
Then ask the body for media.show with the saved path if the snap result did not already show it.
Tell the user the picture is ready. The web console shows it in the viewer.
If no camera is attached, say so.
