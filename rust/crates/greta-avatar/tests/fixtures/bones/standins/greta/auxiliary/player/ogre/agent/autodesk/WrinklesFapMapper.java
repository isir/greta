package greta.auxiliary.player.ogre.agent.autodesk;

import greta.core.animation.mpeg4.fap.FAPFrame;
import vib.auxiliary.player.ogre.natives.Entity;

/** The wrinkles are switched off (bin/Greta.ini, OGRE_WRINKLES). */
class WrinklesFapMapper extends FapMapper {
    final boolean wrinklesAviable = false;

    WrinklesFapMapper(Entity entity, String material, int target) {}

    @Override
    public void applyFap(FAPFrame frame) {}
}
