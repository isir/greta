package vib.auxiliary.player.ogre.natives;

public interface Node {
    void _update(boolean children, boolean parentHasChanged);
    Quaternion _getDerivedOrientation();
    boolean isNull();
}
