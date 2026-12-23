shader_type spatial;
// Skin, clothes and hair, as bin/Player/Data/Shaders/Basic/base.material has Ogre draw them: lit from the outside on
// both sides, without shine, and cut at 1 before the picture is multiplied.
render_mode unshaded, cull_disabled;

#include "light.gdshaderinc"

const float SHARE_OF_ALL_SIDES = 0.5;
const float SHARE_OF_LAMPS = 0.8;

uniform sampler2D picture : filter_linear_mipmap_anisotropic, repeat_enable;

varying vec3 light;

void vertex() {
	vec3 place = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz;
	vec3 normal = normalize(mat3(MODEL_MATRIX) * NORMAL);
	light = SHARE_OF_ALL_SIDES * FROM_ALL_SIDES;
	for (int i = 0; i < LAMPS; i++) {
		light += SHARE_OF_LAMPS * BRIGHT[i] * max(dot(normal, normalize(LAMP[i] - place)), 0.0);
	}
	light = min(light, 1.0);
}

void fragment() {
	ALBEDO = texture(picture, UV).rgb * light;
}
