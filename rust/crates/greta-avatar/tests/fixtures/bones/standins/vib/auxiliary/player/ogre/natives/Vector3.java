package vib.auxiliary.player.ogre.natives;

/** Ogre's vector: single precision, as its library is built. */
public class Vector3 {
    final float x, y, z;

    public Vector3(double x, double y, double z) {
        this.x = (float) x;
        this.y = (float) y;
        this.z = (float) z;
    }

    public double getx() { return x; }
    public double gety() { return y; }
    public double getz() { return z; }

    public float distance(Vector3 other) {
        float dx = x - other.x, dy = y - other.y, dz = z - other.z;
        return (float) Math.sqrt(dx * dx + dy * dy + dz * dz);
    }
}
