// The light of the Ogre player's default environment (bin/Environments/Empty.xml).
//
// Ogre reckons with the numbers of the pictures as they are. So do these shaders: the renderer "Compatibility" writes
// an unshaded ALBEDO to the screen unchanged (0.5 gives 128; measured with Godot 4.8).

const vec3 FROM_ALL_SIDES = vec3(0.7, 0.6, 0.5);
const int LAMPS = 4;
const vec3 LAMP[LAMPS] = {
	vec3(-200.0, 200.0, 200.0), vec3(200.0, 1.5, 200.0), vec3(0.0, 500.0, -1500.0), vec3(0.0, 1.5, 1.0)
};
const float BRIGHT[LAMPS] = { 0.4, 0.7, 0.2, 0.1 };
