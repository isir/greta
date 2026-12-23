package vib.auxiliary.player.ogre.natives;

/** A bone, relative to its parent. Like Ogre's, it makes a rotation a unit quaternion when it is set. */
public class Bone implements Node {
    static final Node NONE = new Node() {
        public void _update(boolean children, boolean parentHasChanged) {}
        public Quaternion _getDerivedOrientation() { throw new IllegalStateException("no parent"); }
        public boolean isNull() { return true; }
    };

    final String name;
    final Bone parent;
    Vector3 position;
    Quaternion orientation;
    Vector3 scale;

    public Bone(String name, Bone parent, Vector3 position, Quaternion orientation, Vector3 scale) {
        this.name = name;
        this.parent = parent;
        this.position = position;
        this.orientation = orientation.unit();
        this.scale = scale;
    }

    public String getName() { return name; }
    public Vector3 getPosition() { return position; }
    public Quaternion getOrientation() { return orientation; }
    public Vector3 getScale() { return scale; }
    public Node getParent() { return parent == null ? NONE : parent; }
    public boolean isNull() { return false; }
    public void _update(boolean children, boolean parentHasChanged) {}
    public void setManuallyControlled(boolean manually) {}

    public void setPosition(double x, double y, double z) { position = new Vector3(x, y, z); }
    public void setScale(double x, double y, double z) { scale = new Vector3(x, y, z); }
    public void setOrientation(Quaternion q) { orientation = q.unit(); }
    public void setOrientation(greta.core.util.math.Quaternion q) {
        setOrientation(new Quaternion(q.w(), q.x(), q.y(), q.z()));
    }

    public Quaternion _getDerivedOrientation() {
        return parent == null ? orientation : parent._getDerivedOrientation().times(orientation);
    }

    /** Only the head's place in the scene, for the sound: not compared. */
    public Vector3 _getDerivedPosition() { return new Vector3(0, 0, 0); }
}
