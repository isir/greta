extends RefCounted
## The connection to greta-avatar on this computer, and its messages
## (rust/crates/greta-avatar/src/wire.rs writes them).

const HELLO := 1
const POSE := 2
const SOUND := 3
const STOP := 4

## Seconds between two attempts.
const AGAIN := 0.5

## A bone in a pose: its number, then rotation x y z w, place x y z, size x y z.
const BONE := 2 + 10 * 4

var _port: int
var _stream := StreamPeerTCP.new()
var _next_attempt := 0.0
## What has come of a message that is not whole.
var _rest := PackedByteArray()


func _init(port: int) -> void:
	_port = port


func connected() -> bool:
	return _stream.get_status() == StreamPeerSocket.STATUS_CONNECTED


## What has come since the last time. Connects, and connects again, by itself.
func poll(now: float) -> Array[Dictionary]:
	_stream.poll()
	match _stream.get_status():
		StreamPeerSocket.STATUS_CONNECTED:
			var bytes := _stream.get_available_bytes()
			if bytes > 0:
				var got: Array = _stream.get_partial_data(bytes)
				if got[0] == OK:
					return feed(got[1])
		StreamPeerSocket.STATUS_CONNECTING:
			pass
		_:
			if now >= _next_attempt:
				_next_attempt = now + AGAIN
				_rest.clear()
				_stream = StreamPeerTCP.new()
				_stream.connect_to_host("127.0.0.1", _port)
	return []


## The messages that are whole with these bytes.
func feed(bytes: PackedByteArray) -> Array[Dictionary]:
	_rest.append_array(bytes)
	var messages: Array[Dictionary] = []
	var at := 0
	while _rest.size() - at >= 4:
		var end := at + 4 + _rest.decode_u32(at)
		if _rest.size() < end:
			break
		var message := _read(_rest.slice(at + 4, end))
		if message:
			messages.append(message)
		at = end
	if at > 0:
		_rest = _rest.slice(at)
	return messages


## Empty for a kind that this client does not know.
static func _read(bytes: PackedByteArray) -> Dictionary:
	match bytes[0] if bytes else 0:
		HELLO:
			var hello := _json(bytes.slice(1))
			return {
				kind = "hello",
				version = int(hello.version),
				character = hello.character,
				glb = hello.glb,
				bones = PackedStringArray(hello.bones),
			}
		POSE:
			var bones := {}
			for i in bytes.decode_u16(6):
				var at := 8 + i * BONE
				var n := bytes.slice(at + 2, at + BONE).to_float32_array()
				bones[bytes.decode_u16(at)] = [
					Quaternion(n[0], n[1], n[2], n[3]),
					Vector3(n[4], n[5], n[6]),
					Vector3(n[7], n[8], n[9]),
				]
			return {kind = "pose", half = bytes[1], frame = bytes.decode_s32(2), bones = bones}
		SOUND:
			var from := 5 + bytes.decode_u32(1)
			var sound := _json(bytes.slice(5, from))
			return {
				kind = "sound",
				request = sound.request,
				start = float(sound.start),
				rate = int(sound.rate),
				channels = int(sound.channels),
				pcm = bytes.slice(from),
			}
		STOP:
			return {kind = "stop", request = _json(bytes.slice(1)).request}
	return {}


static func _json(bytes: PackedByteArray) -> Dictionary:
	return JSON.parse_string(bytes.get_string_from_utf8())
