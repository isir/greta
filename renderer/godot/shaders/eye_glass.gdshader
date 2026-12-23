shader_type spatial;
// The glass over the eyes (base/alpha/eye in bin/Player/Data/Shaders/Basic/base.material): it adds a grey and its
// shine to what is behind.
render_mode unshaded, blend_add, depth_draw_never;

#include "light.gdshaderinc"

const float GREY = 0.1405;
const float SMALLNESS = 127.0;

varying vec3 place;
varying vec3 normal;

void vertex() {
	place = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz;
	normal = mat3(MODEL_MATRIX) * NORMAL;
}

void fragment() {
	vec3 to_camera = normalize(CAMERA_POSITION_WORLD - place);
	float shine = 0.0;
	for (int i = 0; i < LAMPS; i++) {
		vec3 to_lamp = normalize(LAMP[i] - place);
		float seen = step(0.0, dot(normal, to_lamp));
		shine += seen * BRIGHT[i] * pow(max(dot(normalize(normal), normalize(to_lamp + to_camera)), 0.0), SMALLNESS);
	}
	ALBEDO = min(vec3(GREY + shine), 1.0);
}
