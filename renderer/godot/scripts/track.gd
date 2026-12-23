extends RefCounted
## The poses of one half of her, body or face, and what is between two of them. A pose is a dictionary: number of the
## bone → [rotation, place, size].

## Seconds between two frames of Greta's.
const FRAME := 0.04

var _frames := PackedInt32Array()
var _poses: Array[Dictionary] = []


func clear() -> void:
	_frames.clear()
	_poses.clear()


func waiting() -> int:
	return _poses.size()


## The same number again is the same frame with more in it.
func add(frame: int, pose: Dictionary) -> void:
	if _frames and frame <= _frames[-1]:
		if frame == _frames[-1]:
			_poses[-1] = pose
		return
	_frames.append(frame)
	_poses.append(pose)


## The pose at a time of Greta's, which never goes back. A pose stays until one frame before the next: no slow drift
## through a pause in which none came. Empty before the first one has come.
func at(time: float) -> Dictionary:
	if not _poses:
		return {}
	var frame := time / FRAME
	while _frames.size() > 1 and frame >= _frames[1]:
		_frames.remove_at(0)
		_poses.pop_front()
	if _frames.size() == 1:
		return _poses[0]
	var way := frame - (_frames[1] - 1)
	return _between(_poses[0], _poses[1], way) if way > 0 else _poses[0]


static func _between(a: Dictionary, b: Dictionary, way: float) -> Dictionary:
	var between := {}
	for bone: int in b:
		var to: Array = b[bone]
		var from: Array = a.get(bone, to)
		between[bone] = [
			from[0].slerp(to[0], way),
			from[1].lerp(to[1], way),
			from[2].lerp(to[2], way),
		]
	return between
