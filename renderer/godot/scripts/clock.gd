extends RefCounted
## Greta's time, from when her frames arrive: the two programs have no common clock. All in seconds.

## The picture is this much behind, so that a frame that is a little late is still there in time.
const BEHIND := 0.1
## Further away than this it is another clock: the core was started again, or this window stood still.
const FAR := 1.0
## Per second, so that the clock follows another computer's that is a little slower or faster.
const LEAK := 1e-4

## Between our clock and hers: the smallest difference counts, for that frame was the fastest on its way.
var _difference := 0.0
var _last := 0.0
var _runs := false


func runs() -> bool:
	return _runs


func reset() -> void:
	_runs = false


## A frame of this time of hers has come.
func arrived(frame_time: float, now: float) -> void:
	var difference := now - frame_time
	var before := _difference + (now - _last) * LEAK
	if _runs and absf(difference - before) <= FAR:
		_difference = minf(difference, before)
	else:
		_difference = difference
	_last = now
	_runs = true


## What to show now.
func time(now: float) -> float:
	return now - _difference - BEHIND
