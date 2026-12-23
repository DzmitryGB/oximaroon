import QtQuick
import QtQuick.Shapes

// Shown from launch until the main window has drawn. It is loaded first and loads main.qml once it
// is on screen. Loading main.qml blocks the GUI thread, so only Animators are used here: they run on
// the render thread and carry on meanwhile.
QtObject {
    id: boot
    property var app: null      // the main window

    function load() {
        var component = Qt.createComponent(Qt.resolvedUrl("main.qml"))
        if (component.status === Component.Ready) app = component.createObject(null)
        if (!app) {
            console.error("oximaroon: startup failed: " + component.errorString())
            Qt.exit(1)
        }
    }

    property Window splash: Window {
        id: window
        property bool started: false
        flags: Qt.SplashScreen | Qt.FramelessWindowHint
        width: 200; height: 200
        x: Screen.virtualX + (Screen.width - width) / 2
        y: Screen.virtualY + (Screen.height - height) / 2
        color: "transparent"
        visible: true
        onFrameSwapped: if (!started) { started = true; Qt.callLater(boot.load) }

        // A light blue arc going round the logo.
        Shape {
            anchors.fill: parent
            preferredRendererType: Shape.CurveRenderer
            ShapePath {
                strokeColor: "#6cc8ff"; strokeWidth: 6; fillColor: "transparent"
                capStyle: ShapePath.RoundCap
                PathAngleArc { centerX: 100; centerY: 100; radiusX: 92; radiusY: 92; startAngle: 0; sweepAngle: 100 }
            }
            RotationAnimator on rotation { from: 0; to: 360; duration: 1100; loops: Animation.Infinite }
        }

        // The logo (assets/logo/xi.svg), pulsing.
        Item {
            width: 256; height: 256
            anchors.centerIn: parent
            scale: 0.42
            Item {
                anchors.fill: parent
                SequentialAnimation on scale {
                    loops: Animation.Infinite
                    ScaleAnimator { from: 1; to: 1.08; duration: 550; easing.type: Easing.InOutSine }
                    ScaleAnimator { from: 1.08; to: 1; duration: 550; easing.type: Easing.InOutSine }
                }
                Shape {
                    preferredRendererType: Shape.CurveRenderer
                    ShapePath {
                        strokeColor: "transparent"
                        fillGradient: LinearGradient {
                            x1: 0; y1: 0; x2: 256; y2: 256
                            GradientStop { position: 0; color: "#86340f" }
                            GradientStop { position: 1; color: "#2e0b14" }
                        }
                        PathRectangle { width: 256; height: 256; radius: 56 }
                    }
                }
                Shape {
                    preferredRendererType: Shape.CurveRenderer
                    transform: Scale { origin.x: 128; origin.y: 128; xScale: 1.4; yScale: 1.4 }
                    ShapePath {
                        strokeColor: "#f7ece0"; strokeWidth: 16; fillColor: "transparent"
                        capStyle: ShapePath.RoundCap; joinStyle: ShapePath.RoundJoin
                        PathSvg { path: "M66 100V76H190V100 M66 156V180H190V156 M98 128H158" }
                    }
                    ShapePath {
                        strokeColor: "#6cc8ff"; strokeWidth: 7; fillColor: "#ffffff"
                        PathSvg { path: "M88 118H108V138H88Z M148 118H168V138H148Z" }
                    }
                }
            }
        }
    }

    property Connections drawn: Connections {
        target: boot.app
        function onFrameSwapped() { boot.splash.close() }
    }
    // Should the main window never report a frame, the splash still goes.
    property Timer patience: Timer {
        interval: 10000
        running: boot.app !== null
        onTriggered: boot.splash.close()
    }
}
