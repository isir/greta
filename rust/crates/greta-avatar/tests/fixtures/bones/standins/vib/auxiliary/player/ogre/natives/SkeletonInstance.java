package vib.auxiliary.player.ogre.natives;

import java.util.ArrayList;
import java.util.List;

/** The skeleton of the one character in the scene; the probe fills it. */
public class SkeletonInstance {
    public static final List<Bone> BONES = new ArrayList<Bone>();

    public boolean hasBone(String name) { return getBone(name) != null; }
    public Bone getBone(int handle) { return BONES.get(handle); }
    public Bone getRootBone() { return BONES.get(0); }
    public int getNumBones() { return BONES.size(); }

    public Bone getBone(String name) {
        for (Bone bone : BONES) {
            if (bone.name.equals(name)) {
                return bone;
            }
        }
        return null;
    }
}
