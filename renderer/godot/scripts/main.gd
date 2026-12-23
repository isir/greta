extends Node3D
## The agent's window. greta-avatar says how she stands; here she is drawn (rust/README.md).

const Clock := preload("res://scripts/clock.gd")
const Figure := preload("res://scripts/figure.gd")
const Link := preload("res://scripts/link.gd")
const Track := preload("res://scripts/track.gd")
const Voice := preload("res://scripts/voice.gd")

## Of the messages.
const VERSION := 1

## The camera of the configurations with the Ogre player: head and shoulders.
const PORTRAIT := Vector3(0.0106, 1.5946, 0.70)
const WHOLE_BODY := Vector3(0.0, 0.88, 3.7)

var _port := 9913
var _log: FileAccess
## Where pictures go, and of which frames, counted from the first that comes.
var _folder := ""
var _wanted: Array[int] = []
## The one that she stands for now: Godot moves the skin only after `_process`, so it is taken before the next.
var _picture := -1

var _link: Link
var _clock := Clock.new()
## Body and face.
var _tracks: Array[Track] = [Track.new(), Track.new()]
var _first_frame := -1
## Why there is no character to be seen, although greta-avatar is there.
var _fault := ""

@onready var _figure: Figure = $Figure
@onready var _voice: Voice = $Voice
@onready var _camera: Camera3D = $Camera
@onready var _says: Label = $Says


func _ready() -> void:
	var fault := _read_options(OS.get_cmdline_user_args())
	if fault:
		printerr("%s\nafter --: [--port 9913] [--body] [--log <file>] [--pictures <folder> --at <frame>,<frame>...]" % fault)
		get_tree().quit(2)
		set_process(false)
		return
	_link = Link.new(_port)


func _process(_delta: float) -> void:
	if _picture >= 0:
		_save()
	var messages := _link.poll(Time.get_ticks_usec() / 1e6)
	# Not before: were this program held up in between, what came meanwhile would seem to have been faster than it was,
	# and the clock would jump ahead.
	var now := Time.get_ticks_usec() / 1e6
	for message in messages:
		_handle(message, now)
	var time := _clock.time(now) if _clock.runs() else -INF
	_voice.update(time)
	_picture = _picture_due(time)
	if _picture >= 0:
		time = (_first_frame + _picture) * Track.FRAME
	for track in _tracks:
		_figure.set_bones(track.at(time))
	_says.text = _waits_for()
	if _log and _clock.runs():
		_tell_log({now = now, time = time, heard = _voice.heard(), bones = _figure.bones()})


func _unhandled_key_input(event: InputEvent) -> void:
	if event is InputEventKey and event.pressed and not event.echo and event.keycode == KEY_B:
		_camera.position = WHOLE_BODY if _camera.position == PORTRAIT else PORTRAIT


func _handle(message: Dictionary, now: float) -> void:
	match message.kind:
		"hello":
			_clock.reset()
			for track in _tracks:
				track.clear()
			_voice.clear()
			if message.version != VERSION:
				_fault = "greta-avatar speaks version %d, this window %d" % [message.version, VERSION]
			else:
				_fault = _figure.show_character(message.glb, message.bones)
			if _fault:
				printerr(_fault)
		"pose":
			if _fault:
				return
			_tracks[message.half].add(message.frame, message.bones)
			if message.frame >= 0:
				_clock.arrived(message.frame * Track.FRAME, now)
				if _first_frame < 0:
					_first_frame = message.frame
		"sound":
			_voice.add(message.request, message.start, message.rate, message.channels, message.pcm)
		"stop":
			_voice.stop(message.request)


## What the user reads while there is nothing to see.
func _waits_for() -> String:
	if not _link.connected():
		return "Waiting for greta-avatar on port %d" % _port
	if _fault:
		return _fault
	return "" if _clock.runs() else "Waiting for greta-core"


#region For the checks

func _read_options(args: PackedStringArray) -> String:
	var i := 0
	while i < args.size():
		var option := args[i]
		if option == "--body":
			_camera.position = WHOLE_BODY
			i += 1
			continue
		if option not in ["--port", "--log", "--pictures", "--at"]:
			return "unknown argument %s" % option
		if i + 1 == args.size():
			return "%s needs a value" % option
		var value := args[i + 1]
		i += 2
		match option:
			"--port":
				if not value.is_valid_int() or int(value) < 1 or int(value) > 65535:
					return "--port needs a port, not %s" % value
				_port = int(value)
			"--log":
				_log = FileAccess.open(value, FileAccess.WRITE)
				if not _log:
					return "%s: %s" % [value, error_string(FileAccess.get_open_error())]
			"--pictures":
				_folder = value
			"--at":
				for frame in value.split(","):
					if not frame.is_valid_int() or int(frame) < 0:
						return "--at needs numbers of frames, not %s" % value
					_wanted.append(int(frame))
				_wanted.sort()
	if (_folder == "") != _wanted.is_empty():
		return "--pictures and --at belong together"
	return ""


## At once in the file, for whoever ends this program and reads it.
func _tell_log(line: Dictionary) -> void:
	_log.store_line(JSON.stringify(line, "", true, true))
	_log.flush()


## The next picture that is wanted, if its time has come; else −1.
func _picture_due(time: float) -> int:
	if _wanted and _first_frame >= 0 and time >= (_first_frame + _wanted[0]) * Track.FRAME:
		return _wanted.pop_front()
	return -1


func _save() -> void:
	# Now, and also when other windows cover this one, for then Godot draws nothing by itself.
	RenderingServer.force_draw()
	var path := _folder.path_join("%04d.png" % _picture)
	var error := get_viewport().get_texture().get_image().save_png(path)
	if error != OK:
		printerr("%s: %s" % [path, error_string(error)])
	if error != OK or not _wanted:
		get_tree().quit(0 if error == OK else 1)

#endregion
