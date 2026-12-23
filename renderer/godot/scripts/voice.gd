extends Node
## Her sounds, each at its time of Greta's: what is heard belongs to the picture that is shown.

## Up to this much too late, a sound is played whole all the same: the next picture is never further away.
const LATE := 0.04

## What has not begun: request, start, stream.
var _waiting: Array[Dictionary] = []


## 16 bits, little-endian, one channel or two.
func add(request: String, start: float, rate: int, channels: int, pcm: PackedByteArray) -> void:
	var stream := AudioStreamWAV.new()
	stream.format = AudioStreamWAV.FORMAT_16_BITS
	stream.mix_rate = rate
	stream.stereo = channels == 2
	stream.data = pcm
	_waiting.append({request = request, start = start, stream = stream})


## Begins what is due at this time of Greta's.
func update(time: float) -> void:
	var first_heard := time + _delay()
	var later: Array[Dictionary] = []
	for sound in _waiting:
		if first_heard < sound.start:
			later.append(sound)
		else:
			_begin(sound, first_heard - sound.start)
	_waiting = later


## Ends the sounds of a request, also those that have not begun.
func stop(request: String) -> void:
	_waiting = _waiting.filter(func(sound: Dictionary) -> bool: return sound.request != request)
	for player in get_children():
		if player.get_meta("request") == request:
			player.free()


func clear() -> void:
	_waiting.clear()
	for player in get_children():
		player.free()


## For each request that is played, the second of its sound that is heard now.
func heard() -> Dictionary:
	var places := {}
	# Or the next piece is mixed between the two questions.
	AudioServer.lock()
	for player: AudioStreamPlayer in get_children():
		if player.playing:
			places[player.get_meta("request")] = player.get_playback_position() - _delay()
	AudioServer.unlock()
	return places


func _begin(sound: Dictionary, late: float) -> void:
	var stream: AudioStreamWAV = sound.stream
	if late >= stream.get_length():
		return
	var player := AudioStreamPlayer.new()
	player.stream = stream
	player.set_meta("request", sound.request)
	player.finished.connect(player.queue_free)
	add_child(player)
	player.play(0.0 if late < LATE else late)


## From now until what is played now is heard: Godot mixes sound in pieces, and the loudspeaker takes its time.
static func _delay() -> float:
	return AudioServer.get_time_to_next_mix() + AudioServer.get_output_latency()
