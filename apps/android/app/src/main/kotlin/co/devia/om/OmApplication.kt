package co.devia.om

import android.app.Application

class OmApplication : Application() {
    /** One for the whole app, made when first needed. */
    val om: Om by lazy { Om(BuildConfig.SERVER, KeystoreSessions(this)) }
}
