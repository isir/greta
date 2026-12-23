//! The joints a body animation turns and the BAP that carries each axis (`JointType`, in the order of its enum; the
//! numbers are the places in `BAPType`).

/// A joint: its place in `TABLE`.
pub type JointId = usize;

/// How many joints there are (`JointType.NUMJOINTS`).
pub const JOINTS: usize = TABLE.len();

/// The joint of that name (`JointType.valueOf`), case included.
pub fn joint(name: &str) -> Option<JointId> {
    TABLE.iter().position(|(joint, _)| *joint == name)
}

/// The name of a joint.
pub fn name(joint: JointId) -> &'static str {
    TABLE[joint].0
}

/// The BAP of the rotations around X, Y and Z; 0 (`null_bap`, never sent) for an axis the joint does not have.
pub fn channels(joint: JointId) -> [usize; 3] {
    TABLE[joint].1
}

/// `(name, [X, Y, Z])`.
const TABLE: [(&str, [usize; 3]); 89] = [
    ("HumanoidRoot", [186, 184, 185]),
    ("sacroiliac", [1, 2, 3]),
    ("l_hip", [4, 8, 6]),
    ("l_knee", [10, 12, 0]),
    ("l_ankle", [14, 16, 0]),
    ("l_subtalar", [0, 0, 18]),
    ("l_midtarsal", [0, 0, 20]),
    ("l_metatarsal", [22, 0, 0]),
    ("r_hip", [5, 9, 7]),
    ("r_knee", [11, 13, 0]),
    ("r_ankle", [15, 17, 0]),
    ("r_subtalar", [0, 0, 19]),
    ("r_midtarsal", [0, 0, 21]),
    ("r_metatarsal", [23, 0, 0]),
    ("vl5", [122, 121, 120]),
    ("vl4", [119, 118, 117]),
    ("vl3", [116, 115, 114]),
    ("vl2", [113, 112, 111]),
    ("vl1", [110, 109, 108]),
    ("vt12", [107, 106, 105]),
    ("vt11", [104, 103, 102]),
    ("vt10", [101, 100, 99]),
    ("vt9", [98, 97, 96]),
    ("vt8", [95, 94, 93]),
    ("vt7", [92, 91, 90]),
    ("vt6", [89, 88, 87]),
    ("vt5", [86, 85, 84]),
    ("vt4", [83, 82, 81]),
    ("vt3", [80, 79, 78]),
    ("vt2", [77, 76, 75]),
    ("vt1", [74, 73, 72]),
    ("vc7", [71, 70, 69]),
    ("vc6", [68, 67, 66]),
    ("vc5", [65, 64, 63]),
    ("vc4", [62, 61, 60]),
    ("vc3", [59, 58, 57]),
    ("vc2", [56, 55, 54]),
    ("vc1", [53, 52, 51]),
    ("skullbase", [50, 49, 48]),
    ("l_eyeball_joint", [0, 0, 0]),
    ("r_eyeball_joint", [0, 0, 0]),
    ("l_sternoclavicular", [0, 26, 24]),
    ("l_acromioclavicular", [0, 30, 28]),
    ("l_shoulder", [32, 36, 34]),
    ("l_elbow", [38, 40, 0]),
    ("l_wrist", [44, 46, 42]),
    ("l_thumb1", [171, 173, 175]),
    ("l_thumb2", [177, 0, 0]),
    ("l_thumb3", [179, 0, 0]),
    ("l_index0", [0, 0, 159]),
    ("l_index1", [163, 165, 161]),
    ("l_index2", [0, 0, 167]),
    ("l_index3", [0, 0, 169]),
    ("l_middle0", [0, 0, 147]),
    ("l_middle1", [151, 153, 149]),
    ("l_middle2", [0, 0, 155]),
    ("l_middle3", [0, 0, 157]),
    ("l_ring0", [0, 0, 135]),
    ("l_ring1", [139, 141, 137]),
    ("l_ring2", [0, 0, 143]),
    ("l_ring3", [0, 0, 145]),
    ("l_pinky0", [0, 0, 123]),
    ("l_pinky1", [127, 129, 125]),
    ("l_pinky2", [0, 0, 131]),
    ("l_pinky3", [0, 0, 133]),
    ("r_sternoclavicular", [0, 27, 25]),
    ("r_acromioclavicular", [0, 31, 29]),
    ("r_shoulder", [33, 37, 35]),
    ("r_elbow", [39, 41, 0]),
    ("r_wrist", [45, 47, 43]),
    ("r_thumb1", [172, 174, 176]),
    ("r_thumb2", [178, 0, 0]),
    ("r_thumb3", [180, 0, 0]),
    ("r_index0", [0, 0, 160]),
    ("r_index1", [164, 166, 162]),
    ("r_index2", [0, 0, 168]),
    ("r_index3", [0, 0, 170]),
    ("r_middle0", [0, 0, 148]),
    ("r_middle1", [152, 154, 150]),
    ("r_middle2", [0, 0, 156]),
    ("r_middle3", [0, 0, 158]),
    ("r_ring0", [0, 0, 136]),
    ("r_ring1", [140, 142, 138]),
    ("r_ring2", [0, 0, 144]),
    ("r_ring3", [0, 0, 146]),
    ("r_pinky0", [0, 0, 124]),
    ("r_pinky1", [128, 130, 126]),
    ("r_pinky2", [0, 0, 132]),
    ("r_pinky3", [0, 0, 134]),
];
