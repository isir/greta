extends Node3D
## The character: a .glb that `greta-avatar convert` has made, and its bones.

const SKIN := preload("res://shaders/skin.gdshader")
const EYE_GLASS := preload("res://shaders/eye_glass.gdshader")

var _path := ""
var _scene: Node
var _skeleton: Skeleton3D
## The skeleton's bone for each number of the hello.
var _bones := PackedInt32Array()


## Empty, or why the character cannot be shown. The same file again is not read again.
func show_character(path: String, names: PackedStringArray) -> String:
	if path != _path or not _skeleton:
		var why := _load(path)
		if why:
			return why
	_bones.clear()
	for bone_name in names:
		var bone := _skeleton.find_bone(bone_name)
		if bone < 0:
			return "%s has no bone %s" % [path, bone_name]
		_bones.append(bone)
	return ""


func set_bones(pose: Dictionary) -> void:
	if not _skeleton:
		return
	for number: int in pose:
		var bone := _bones[number]
		var to: Array = pose[number]
		_skeleton.set_bone_pose_rotation(bone, to[0])
		_skeleton.set_bone_pose_position(bone, to[1])
		_skeleton.set_bone_pose_scale(bone, to[2])


## All bones as Godot holds them, in the order of the hello: rotation x y z w, place, size.
func bones() -> Array:
	var all := []
	for bone in _bones:
		var turn := _skeleton.get_bone_pose_rotation(bone)
		var place := _skeleton.get_bone_pose_position(bone)
		var size := _skeleton.get_bone_pose_scale(bone)
		all.append([turn.x, turn.y, turn.z, turn.w, place.x, place.y, place.z, size.x, size.y, size.z])
	return all


func _load(path: String) -> String:
	if _scene:
		_scene.free()
	_skeleton = null
	_path = path
	if not FileAccess.file_exists(path):
		return "There is no %s: greta-avatar convert makes it" % path
	var document := GLTFDocument.new()
	var state := GLTFState.new()
	var error := document.append_from_file(path, state)
	if error != OK:
		return "%s cannot be read: %s" % [path, error_string(error)]
	_scene = document.generate_scene(state)
	if not _scene:
		return "%s shows nothing" % path
	add_child(_scene)
	_skeleton = _find("Skeleton3D")
	var mesh: MeshInstance3D = _find("MeshInstance3D")
	if not _skeleton or not mesh:
		_skeleton = null
		return "%s has no figure" % path
	for surface in mesh.get_surface_override_material_count():
		mesh.set_surface_override_material(surface, _surface(mesh.mesh.surface_get_material(surface)))
	return ""


func _find(type: String) -> Node:
	var found := _scene.find_children("*", type, true, false)
	return found[0] if found else null


## Ogre's light instead of Godot's.
static func _surface(from: BaseMaterial3D) -> ShaderMaterial:
	var surface := ShaderMaterial.new()
	if from.albedo_texture:
		surface.shader = SKIN
		surface.set_shader_parameter("picture", from.albedo_texture)
	else:
		surface.shader = EYE_GLASS
	return surface
