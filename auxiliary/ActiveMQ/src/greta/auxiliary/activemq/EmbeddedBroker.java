/*
 * This file is part of Greta.
 *
 * Greta is free software: you can redistribute it and/or modify
 * it under the terms of the GNU Lesser General Public License as published by
 * the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * Greta is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU Lesser General Public License for more details.
 *
 * You should have received a copy of the GNU Lesser General Public License
 * along with Greta.  If not, see <https://www.gnu.org/licenses/>.
 *
 */
package greta.auxiliary.activemq;

import greta.core.util.log.Logs;
import org.apache.activemq.broker.BrokerService;

/**
 * In-process ActiveMQ broker with an OpenWire connector (Greta modules) and a STOMP connector (external clients).
 */
public class EmbeddedBroker {

    private String openwirePort = ActiveMQBase.DEFAULT_ACTIVEMQ_PORT;
    private String stompPort = "61613";
    private BrokerService broker;

    public EmbeddedBroker() {
        start();
    }

    private synchronized void start() {
        stop();
        try {
            BrokerService b = new BrokerService();
            b.setBrokerName("greta-embedded");
            b.setPersistent(false);
            b.setUseJmx(false);
            b.setSchedulerSupport(false);
            b.setUseShutdownHook(true);
            b.addConnector("tcp://0.0.0.0:" + openwirePort);
            if (stompPort != null && !stompPort.isEmpty()) {
                b.addConnector("stomp://0.0.0.0:" + stompPort);
            }
            b.start();
            b.waitUntilStarted();
            broker = b;
            Logs.info("EmbeddedBroker: openwire " + openwirePort + ", stomp " + stompPort);
        } catch (Exception ex) {
            Logs.error("EmbeddedBroker: cannot start: " + ex.getMessage());
        }
    }

    public synchronized void stop() {
        if (broker != null) {
            try {
                broker.stop();
                broker.waitUntilStopped();
            } catch (Exception ex) {
                Logs.error("EmbeddedBroker: cannot stop: " + ex.getMessage());
            }
            broker = null;
        }
    }

    public String getOpenwirePort() {
        return openwirePort;
    }

    public void setOpenwirePort(String port) {
        if (!port.equals(openwirePort)) {
            openwirePort = port;
            start();
        }
    }

    public String getStompPort() {
        return stompPort;
    }

    public void setStompPort(String port) {
        if (!port.equals(stompPort)) {
            stompPort = port;
            start();
        }
    }
}
