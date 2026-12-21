@echo off
rem Historical audio-contacts-d4dad7e example. For the installed build use the local play-tutorial.cmd.
setlocal
set "TEMP=D:\UnturnedRust\temp"
set "TMP=D:\UnturnedRust\temp"
if not exist "D:\UnturnedRust\cache\tutorial-surface-fixes-v1.native-scene.json" (
  echo Tutorial cache is missing. Import Tutorial before starting.
  pause
  exit /b 1
)
"D:\UnturnedRust\releases\audio-contacts-d4dad7e\native-launcher.exe" play --scene "D:\UnturnedRust\cache\tutorial-surface-fixes-v1.native-scene.json" --audio-bank "D:\UnturnedRust\cache\movement-contacts-d4dad7e\movement.native-audio.bank" --collision-surfaces "D:\UnturnedRust\cache\movement-contacts-d4dad7e\collision.native-surfaces.json" --effective-surfaces "D:\UnturnedRust\cache\movement-contacts-d4dad7e\effective.native-surfaces.json" --terrain-surfaces "D:\UnturnedRust\cache\movement-contacts-d4dad7e\terrain.native-surfaces.json" --uncapped %*
if errorlevel 1 pause
