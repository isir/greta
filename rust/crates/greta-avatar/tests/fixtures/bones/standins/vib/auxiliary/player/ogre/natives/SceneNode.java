package vib.auxiliary.player.ogre.natives;

public class SceneNode implements Node {
    private Vector3 position = new Vector3(0, 0, 0);

    public Vector3 getPosition() { return position; }
    public void setPosition(double x, double y, double z) { position = new Vector3(x, y, z); }
    public SceneNode createChildSceneNode(String id) { return new SceneNode(); }
    public Quaternion _getDerivedOrientation() { return new Quaternion(1, 0, 0, 0); }
    public boolean isNull() { return false; }
    public void _update(boolean children, boolean parentHasChanged) {}
    public void attachObject(MovableObject object) {}
    public void addChild(SceneNode child) {}
    public void removeChild(SceneNode child) {}
    public void setVisible(boolean visible, boolean cascade) {}
    public void scale(Vector3 factor) {}
}
