package greta.auxiliary.player.ogre;

import greta.core.util.math.Vec3d;
import vib.auxiliary.player.ogre.natives.Entity;
import vib.auxiliary.player.ogre.natives.Node;
import vib.auxiliary.player.ogre.natives.Quaternion;
import vib.auxiliary.player.ogre.natives.SceneManager;
import vib.auxiliary.player.ogre.natives.Vector3;

/** The conversions are those of the real class; there is no thread and no window. */
public class Ogre {
    public static final boolean DEBUG = false;
    public static boolean realTime = true;

    public static boolean useOpenGL() { return true; }
    public static void callSync(OgreThread.Callback callback) { callback.run(); }
    public static void updateNode(Node node, boolean children, boolean parentHasChanged) {}
    public static Entity createEntity(SceneManager scene, String id, String mesh, boolean visible) {
        return new Entity();
    }

    public static Vector3 convert(Vec3d v) { return new Vector3((float) v.x(), (float) v.y(), (float) v.z()); }
    public static Vec3d convert(Vector3 v) { return new Vec3d(v.getx(), v.gety(), v.getz()); }
    public static Quaternion convert(greta.core.util.math.Quaternion q) {
        return new Quaternion(q.w(), q.x(), q.y(), q.z());
    }
    public static greta.core.util.math.Quaternion convert(Quaternion q) {
        return new greta.core.util.math.Quaternion(q.getx(), q.gety(), q.getz(), q.getw());
    }
}
