package co.devia.om

import android.app.Application

/** The server this app talks to. */
const val SERVER = "https://om.devia.co"

class OmApplication : Application() {
    /** One for the whole app, made when first needed. */
    val om: Om by lazy { Om(SERVER, KeystoreSessions(this)) }
}
