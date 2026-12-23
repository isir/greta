package vib.auxiliary.player.ogre.natives;

/** Ogre's quaternion: single precision, as its library is built. */
public class Quaternion {
    final float w, x, y, z;

    public Quaternion(double w, double x, double y, double z) {
        this.w = (float) w;
        this.x = (float) x;
        this.y = (float) y;
        this.z = (float) z;
    }

    public double getw() { return w; }
    public double getx() { return x; }
    public double gety() { return y; }
    public double getz() { return z; }

    Quaternion times(Quaternion q) {
        return new Quaternion(
                w * q.w - x * q.x - y * q.y - z * q.z,
                w * q.x + x * q.w + y * q.z - z * q.y,
                w * q.y + y * q.w + z * q.x - x * q.z,
                w * q.z + z * q.w + x * q.y - y * q.x);
    }

    Quaternion unit() {
        float norm = (float) Math.sqrt(w * w + x * x + y * y + z * z);
        return new Quaternion(w / norm, x / norm, y / norm, z / norm);
    }
}
