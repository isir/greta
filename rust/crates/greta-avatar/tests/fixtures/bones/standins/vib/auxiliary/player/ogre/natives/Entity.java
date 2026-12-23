package vib.auxiliary.player.ogre.natives;

public class Entity implements MovableObject {
    public SkeletonInstance getSkeleton() { return new SkeletonInstance(); }
    public int getNumSubEntities() { return 0; }
    public SubEntity getSubEntity(int index) { return null; }
}
