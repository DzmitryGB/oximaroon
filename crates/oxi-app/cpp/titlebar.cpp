#include "titlebar.h"

#include <QGuiApplication>
#include <QLibrary>
#include <QWindow>

#include <cstdint>
#include <cstdlib>

#if defined(Q_OS_LINUX) && QT_CONFIG(xcb)
namespace {

// The few pieces of libxcb used here, loaded at run time: Qt's X11 platform has the library in the
// process already, and building needs no X11 headers.
struct Cookie { unsigned int sequence; };
struct AtomReply { uint8_t type; uint8_t pad; uint16_t sequence; uint32_t length; uint32_t atom; };

// Set _GTK_THEME_VARIANT=dark on a window.
void darken(QWindow *window)
{
    auto *x11 = qGuiApp->nativeInterface<QNativeInterface::QX11Application>();
    if (!x11 || !x11->connection())
        return;
    static QLibrary xcb(QStringLiteral("xcb"), 1);
    using Intern = Cookie (*)(void *, uint8_t, uint16_t, const char *);
    using Reply = AtomReply *(*)(void *, Cookie, void **);
    using Change = Cookie (*)(void *, uint8_t, uint32_t, uint32_t, uint32_t, uint8_t, uint32_t, const void *);
    static auto intern = reinterpret_cast<Intern>(xcb.resolve("xcb_intern_atom"));
    static auto reply = reinterpret_cast<Reply>(xcb.resolve("xcb_intern_atom_reply"));
    static auto change = reinterpret_cast<Change>(xcb.resolve("xcb_change_property"));
    if (!intern || !reply || !change)
        return;
    auto atom = [&](const char *name) -> uint32_t {
        AtomReply *r = reply(x11->connection(), intern(x11->connection(), 0, uint16_t(qstrlen(name)), name), nullptr);
        const uint32_t a = r ? r->atom : 0;
        std::free(r);
        return a;
    };
    const uint32_t property = atom("_GTK_THEME_VARIANT");
    const uint32_t utf8 = atom("UTF8_STRING");
    if (property && utf8)
        change(x11->connection(), 0 /* replace */, uint32_t(window->winId()), property, utf8, 8, 4, "dark");
}

// Sees each window as its native window is made, before it is first put on the screen.
class DarkTitleBars : public QObject {
public:
    using QObject::QObject;
    bool eventFilter(QObject *object, QEvent *event) override
    {
        if (event->type() == QEvent::PlatformSurface || event->type() == QEvent::Show) {
            auto *window = qobject_cast<QWindow *>(object);
            if (window && window->isTopLevel() && window->handle())
                darken(window);
        }
        return false;
    }
};

} // namespace
#endif

void oxi_dark_title_bars()
{
#if defined(Q_OS_LINUX) && QT_CONFIG(xcb)
    if (qGuiApp && QGuiApplication::platformName() == QLatin1String("xcb"))
        qGuiApp->installEventFilter(new DarkTitleBars(qGuiApp));
#endif
}
