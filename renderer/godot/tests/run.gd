extends SceneTree
## The tests that need no window:
##     godot --headless --path renderer/godot --script tests/run.gd
## It ends with 1, and says why, when one fails.

const Clock := preload("res://scripts/clock.gd")
const Link := preload("res://scripts/link.gd")
const Track := preload("res://scripts/track.gd")
const Voice := preload("res://scripts/voice.gd")

const BODY := 0

var _failed := 0


func _initialize() -> void:
	# A test that breaks off never comes back.
	create_timer(60).timeout.connect(func() -> void:
		_fail("it stands still")
		quit(1))
	# Before the first frame no node is in the tree.
	await process_frame
	var tests := 0
	for method in get_method_list():
		var test: String = method.name
		if test.begins_with("test_"):
			var before := _failed
			await call(test)
			tests += 1
			print("%s %s" % ["ok    " if _failed == before else "FAILED", test.trim_prefix("test_")])
	print("%d tests, %d faults" % [tests, _failed])
	# Godot gives a sound back only when it mixes the next piece.
	await create_timer(0.3).timeout
	quit(1 if _failed else 0)


func expect(found: Variant, expected: Variant, what := "") -> void:
	if typeof(found) != typeof(expected) or found != expected:
		_fail("%s: %s instead of %s" % [what, found, expected])


func near(found: float, expected: float, what := "", by := 1e-6) -> void:
	if not absf(found - expected) < by:
		_fail("%s: %.9f instead of %.9f" % [what, found, expected])


func _fail(why: String) -> void:
	_failed += 1
	printerr("  " + why)


#region The connection

func message(kind: int, rest: PackedByteArray) -> PackedByteArray:
	var bytes := PackedByteArray()
	bytes.resize(5)
	bytes.encode_u32(0, rest.size() + 1)
	bytes[4] = kind
	bytes.append_array(rest)
	return bytes


## Bone 300, turned by nothing, at (1, 2, 3), of size (4, 5, 6).
func pose_bytes(half: int, frame: int) -> PackedByteArray:
	var bytes := PackedByteArray()
	bytes.resize(7 + 42)
	bytes[0] = half
	bytes.encode_s32(1, frame)
	bytes.encode_u16(5, 1)
	bytes.encode_u16(7, 300)
	var numbers := [0, 0, 0, 1, 1, 2, 3, 4, 5, 6]
	for i in 10:
		bytes.encode_float(9 + 4 * i, numbers[i])
	return message(2, bytes)


func test_messages_in_pieces() -> void:
	var hello := '{"version":1,"character":"lena","glb":"/été/lena.glb","bones":["master","Hips"]}'
	var sound := '{"request":"one","start":1.5,"rate":16000,"channels":1}'.to_utf8_buffer()
	var sound_bytes := PackedByteArray([sound.size(), 0, 0, 0])
	sound_bytes.append_array(sound)
	sound_bytes.append_array(PackedByteArray([1, 0, 255, 127]))
	var bytes := message(1, hello.to_utf8_buffer())
	bytes.append_array(pose_bytes(1, -1))
	bytes.append_array(message(3, sound_bytes))
	bytes.append_array(message(9, PackedByteArray([1, 2, 3])))  # of a later version
	bytes.append_array(message(4, '{"request":"one"}'.to_utf8_buffer()))

	var link := Link.new(0)
	var one_by_one: Array[Dictionary] = []
	for byte in bytes:
		one_by_one.append_array(link.feed(PackedByteArray([byte])))
	for messages: Array[Dictionary] in [one_by_one, link.feed(bytes)]:
		expect(messages.size(), 4, "messages")
		if messages.size() != 4:
			return
		expect(messages[0], {
			kind = "hello",
			version = 1,
			character = "lena",
			glb = "/été/lena.glb",
			bones = PackedStringArray(["master", "Hips"]),
		}, "hello")
		expect(messages[1], {
			kind = "pose",
			half = 1,
			frame = -1,
			bones = {300: [Quaternion.IDENTITY, Vector3(1, 2, 3), Vector3(4, 5, 6)]},
		}, "pose")
		expect(messages[2], {
			kind = "sound",
			request = "one",
			start = 1.5,
			rate = 16000,
			channels = 1,
			pcm = PackedByteArray([1, 0, 255, 127]),
		}, "sound")
		expect(messages[3], {kind = "stop", request = "one"}, "stop")

#endregion
#region The clock: Greta's time is now − difference − 0.1 s

func test_the_clock_takes_the_fastest() -> void:
	var clock := Clock.new()
	expect(clock.runs(), false, "before the first pose")
	clock.arrived(2.00, 50.03)
	expect(clock.runs(), true)
	near(clock.time(50.03), 1.90)
	clock.arrived(2.04, 50.05)  # 48.01: faster
	near(clock.time(50.05), 1.94, "faster")
	clock.arrived(2.08, 50.16)  # 48.08: 70 ms late, which changes nothing
	near(clock.time(50.16), 2.05, "a late one", 1e-4)


func test_the_clock_begins_again() -> void:
	var clock := Clock.new()
	clock.arrived(36.0, 50.0)
	clock.arrived(0.04, 51.0)  # another core
	near(clock.time(51.0), -0.06, "back")
	clock.arrived(100.0, 52.0)
	near(clock.time(52.0), 99.9, "forward")
	clock.reset()
	expect(clock.runs(), false, "after a hello")


## Another computer's clock may be slower or faster than ours by some millionths.
func test_the_clock_follows_another_computer() -> void:
	for speed: float in [0.99995, 1.00005]:
		var clock := Clock.new()
		var worst := 0.0
		for frame in 25 * 60 * 60:
			var time := frame * 0.04
			var now := time * speed
			clock.arrived(time, now)
			worst = maxf(worst, absf(clock.time(now) - (time - 0.1)))
		if worst > 0.001:
			_fail("%f s away at speed %f" % [worst, speed])

#endregion
#region Poses

## A pose in which bone 7 is at `x`, and turned by `angle` about Y.
func pose(x: float, angle := 0.0) -> Dictionary:
	return {7: [Quaternion(Vector3.UP, angle), Vector3(x, 0, 0), Vector3.ONE]}


func place(track: Track, time: float) -> float:
	return track.at(time)[7][1].x


func test_half_way_between_two_frames() -> void:
	var track := Track.new()
	expect(track.at(1.0), {}, "nothing yet")
	track.add(10, pose(1.0))
	track.add(11, pose(2.0, PI / 2))
	near(place(track, 0.39), 1.0, "before the first")
	near(place(track, 0.42), 1.5, "half way")
	near(track.at(0.42)[7][0].angle_to(Quaternion(Vector3.UP, PI / 4)), 0.0, "the turn", 1e-3)
	near(place(track, 0.44), 2.0, "on the frame")
	near(place(track, 9.0), 2.0, "after the last")


## A turn and its opposite in sign are the same: never the long way round.
func test_the_short_way_round() -> void:
	var track := Track.new()
	track.add(10, pose(0.0, 0.1))
	var other := pose(0.0, 0.3)
	other[7][0] = -other[7][0]
	track.add(11, other)
	near(track.at(0.42)[7][0].angle_to(Quaternion(Vector3.UP, 0.2)), 0.0, "the turn", 1e-3)


func test_a_pause_does_not_drift() -> void:
	var track := Track.new()
	track.add(10, pose(1.0))
	near(place(track, 0.5), 1.0)
	track.add(100, pose(2.0))
	near(place(track, 3.96), 1.0, "until the frame before")
	near(place(track, 3.98), 1.5, "then within one frame")
	near(place(track, 4.0), 2.0)


func test_the_start_pose_has_no_time() -> void:
	var track := Track.new()
	track.add(-1, pose(5.0))
	near(place(track, -30.0), 5.0, "at once")
	track.add(0, pose(1.0))
	near(place(track, -0.02), 3.0)
	near(place(track, 0.0), 1.0)


## The same number again takes the place of the one before, an older one is left out.
func test_poses_in_order() -> void:
	var track := Track.new()
	track.add(10, pose(1.0))
	track.add(10, pose(2.0))
	track.add(9, pose(3.0))
	near(place(track, 0.4), 2.0)


## The window stood still for five seconds; then all that has come meanwhile is there at once.
func test_after_a_pause_the_newest_counts() -> void:
	var clock := Clock.new()
	var track := Track.new()
	for frame in 25:
		clock.arrived(frame * 0.04, 10.0 + frame * 0.04)
		track.add(frame, pose(frame))
	near(place(track, clock.time(10.96)), 21.5)
	for frame in range(125, 150):  # what the bridge has kept
		clock.arrived(frame * 0.04, 16.0)
		track.add(frame, pose(frame))
	near(place(track, clock.time(16.0)), 147.0, "the usual 100 ms behind", 0.6)
	expect(track.waiting() <= 4, true, "the old ones are gone")

#endregion
#region The voice

const RATE := 16000


func silence(seconds: float) -> PackedByteArray:
	var pcm := PackedByteArray()
	pcm.resize(roundi(seconds * RATE) * 2)
	return pcm


func a_voice() -> Voice:
	var voice := Voice.new()
	root.add_child(voice)
	return voice


## Which sounds are heard, and where each of them is, to a tenth of a second.
func heard(voice: Voice) -> Dictionary:
	var places := voice.heard()
	for request: String in places:
		places[request] = snappedf(places[request], 0.1)
	return places


func test_it_begins_at_its_time() -> void:
	var voice := a_voice()
	voice.add("a", 1.0, RATE, 1, silence(2.0))
	voice.update(-INF)
	expect(heard(voice), {}, "before the first frame")
	voice.update(0.5)
	expect(heard(voice), {}, "too early")
	voice.update(1.0)
	expect(heard(voice), {"a": 0.0}, "at its time")
	voice.update(1.02)
	expect(voice.get_child_count(), 1, "once")
	voice.free()


## Both channels count, or it would be heard at half the speed.
func test_it_ends_when_it_is_over() -> void:
	for channels: int in [1, 2]:
		var voice := a_voice()
		voice.add("a", 1.0, RATE, channels, silence(0.3 * channels))
		voice.update(1.0)
		var player: AudioStreamPlayer = voice.get_child(0)
		near(player.stream.get_length(), 0.3, "%d channels" % channels)
		while voice.get_child_count() > 0:
			await process_frame
		expect(voice.heard(), {}, "afterwards")
		voice.free()


func test_a_late_sound_begins_inside() -> void:
	var voice := a_voice()
	voice.add("a", 1.0, RATE, 1, silence(2.5))
	voice.update(3.0)
	expect(heard(voice), {"a": 2.0}, "two seconds late")
	voice.add("b", 1.0, RATE, 1, silence(1.5))
	voice.update(3.0)
	expect(heard(voice), {"a": 2.0}, "after its end")
	voice.free()


## A picture may come up to 40 ms after the moment: nothing is cut off at the beginning for that.
func test_a_little_late_nothing_is_cut_off() -> void:
	var voice := a_voice()
	voice.add("a", 1.0, RATE, 1, silence(2.0))
	voice.update(1.03 - Voice._delay())
	# Godot has already read 128 samples ahead.
	near((voice.get_child(0) as AudioStreamPlayer).get_playback_position(), 0.0, "", 0.01)
	voice.free()


func test_stop_ends_it_and_what_waits() -> void:
	var voice := a_voice()
	voice.add("a", 1.0, RATE, 1, silence(2.0))
	voice.add("a", 3.0, RATE, 1, silence(2.0))
	voice.add("b", 1.0, RATE, 1, silence(2.0))
	voice.update(1.0)
	voice.stop("a")
	expect(heard(voice), {"b": 0.0}, "stopped")
	voice.update(3.5)
	expect(heard(voice).has("a"), false, "the one that waited")
	voice.free()


func test_two_sentences_follow() -> void:
	var voice := a_voice()
	voice.add("a", 1.0, RATE, 1, silence(0.5))
	voice.add("b", 1.5, RATE, 1, silence(0.5))
	voice.update(1.0)
	expect(heard(voice), {"a": 0.0})
	voice.update(1.5)
	expect(heard(voice).has("b"), true)
	voice.free()


func test_a_new_hello_ends_all() -> void:
	var window: Node = preload("res://main.tscn").instantiate()
	root.add_child(window)
	var voice: Voice = window.get_node("Voice")
	var sound := {kind = "sound", request = "a", start = 1.0, rate = RATE, channels = 1, pcm = silence(2.0)}
	window._handle(sound, 0.0)
	voice.update(1.0)
	window._handle(sound, 0.0)
	var hello := {kind = "hello", version = 1, character = "x", glb = "/no/such.glb", bones = PackedStringArray()}
	window._handle(hello, 0.0)
	voice.update(1.0)
	expect(voice.heard(), {})
	window.free()

#endregion

#region The window

## A connection over which a frame of right now comes, after this program was held up while it asked.
class HeldUp extends Link:
	func poll(_now: float) -> Array[Dictionary]:
		OS.delay_msec(200)
		var frame := floori(Time.get_ticks_usec() / 1e6 / Track.FRAME)
		return [{kind = "pose", half = 0, frame = frame, bones = {}}]


func test_held_up_the_clock_does_not_jump_ahead() -> void:
	var window: Node = preload("res://main.tscn").instantiate()
	root.add_child(window)
	window.set_process(false)
	window._link = HeldUp.new(0)
	window._process(0.0)
	var now := Time.get_ticks_usec() / 1e6
	var ahead: float = window._clock.time(now) + Clock.BEHIND - now
	if ahead > 0.0:
		_fail("%.3f s ahead of her" % ahead)
	window.free()


func press(key: Key) -> void:
	var event := InputEventKey.new()
	event.keycode = key
	event.pressed = true
	root.push_input(event)


func test_b_shows_the_whole_body_and_back() -> void:
	var window: Node = preload("res://main.tscn").instantiate()
	root.add_child(window)
	var camera: Camera3D = window.get_node("Camera")
	expect(camera.position, Vector3(0.0106, 1.5946, 0.70), "head and shoulders")
	expect(camera.fov, 30.0)
	press(KEY_B)
	expect(camera.position.z > 3.0, true, "the whole body")
	press(KEY_C)
	expect(camera.position.z > 3.0, true, "another key")
	press(KEY_B)
	expect(camera.position, Vector3(0.0106, 1.5946, 0.70), "back")
	expect(window._waits_for(), "Waiting for greta-avatar on port 9913")
	window.free()


## A file that is missing is a sentence for the user, and no fault of the program.
func test_a_character_that_cannot_be_shown() -> void:
	var figure: Node3D = preload("res://scripts/figure.gd").new()
	var why: String = figure.show_character("/no/such.glb", PackedStringArray())
	expect(why, "There is no /no/such.glb: greta-avatar convert makes it")
	figure.set_bones(pose(1.0))
	figure.free()

#endregion
